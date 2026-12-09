// SPDX-License-Identifier: MPL-2.0
//! Native retained Genet content behind Webcue; no Pelt/Inker orchestration.
mod document;
mod rasterizer;
pub use rasterizer::SceneRasterizer;
pub use document::{DocumentCommandResult, GenetDocument, HeldResources};
use genet_render_host::RenderCore;
use netrender::Scene;
use std::{collections::VecDeque, sync::Arc, time::Duration};
use webcue::*;
use wgpu_cue::{RenderContext, Rendered, TextureSource};

pub struct GenetSurface {
    protocol: Protocol,
    report: CapabilityReport,
    viewport: Viewport,
    document: GenetDocument,
    core: Arc<RenderCore>,
    dirty: bool,
    visible: bool,
    revision: u64,
    scene: Option<Scene>,
    render_dirty: bool,
    rasterizer: crate::SceneRasterizer,
    commands: VecDeque<(RequestKey, Command)>,
    outgoing: VecDeque<Event>,
    completion: Option<(RequestKey, Result<Reply>)>,
    semantics: bool,
    publications: PublicationTracker,
}
fn backend(e: impl std::fmt::Display) -> Error {
    Error::Backend(e.to_string())
}
/// The core's device handles. `RenderCore::renderer` is native-only, so a
/// wasm32 build compiles and refuses construction until it has a renderer path.
#[cfg(not(target_arch = "wasm32"))]
fn device_handles(core: &RenderCore) -> Result<netrender::WgpuHandles> {
    Ok(core.renderer().wgpu_device.core.clone())
}
#[cfg(target_arch = "wasm32")]
fn device_handles(_core: &RenderCore) -> Result<netrender::WgpuHandles> {
    Err(Error::Unsupported("genet-cue has no wasm32 renderer path".into()))
}
impl GenetSurface {
    /// Own private renderer/quality state on the core's existing device. The
    /// host and other producers may draw and poll their own renderers freely.
    pub fn new(
        scope: Scope,
        viewport: Viewport,
        address: String,
        html: String,
        resources: HeldResources,
        core: Arc<RenderCore>,
    ) -> Result<Self> {
        let viewport = viewport.validate()?;
        let rasterizer = crate::SceneRasterizer::new(device_handles(&core)?)?;
        let document = GenetDocument::new(viewport, address, html, resources)?;
        let identity = BackendIdentity {
            engine: "genet.livery".into(),
            version: None,
            platform: std::env::consts::OS.into(),
            build_features: vec!["livery".into(), "held-resources".into()],
        };
        let features=Feature::ALL.map(|f| (f,match f {
            Feature::InlineHtml|Feature::Reload|Feature::Mouse|Feature::Scroll|Feature::Keyboard|Feature::Text|Feature::Focus|Feature::Zoom=>Support::Supported,
            Feature::Find=>Support::Partial("new forward queries; reverse/step controls are not exposed".into()),
            Feature::Navigation=>Support::Partial("navigation requests are handed to the host; replacement content is supplied through LoadHtml".into()),
            Feature::Ime=>Support::Partial("retained preedit/commit and logical text-control geometry; the host applies placement and device scale".into()),
            Feature::Semantics|Feature::SemanticActions=>Support::Partial("retained document projection and its advertised actions; no native OS bridge in this adapter".into()),
            Feature::History|Feature::Stop=>Support::Unsupported("host owns acquisition and browsing history".into()),
            Feature::NativeKeyboard=>Support::Unsupported("send canonical logical keys and independent text/IME".into()),
            Feature::ScriptResult|Feature::CookieRead=>Support::Unsupported("static Livery lane has no script engine or cookie store".into()),
            Feature::Capture=>Support::Unsupported("correlated GPU readback is not implemented".into()),
            Feature::Touch|Feature::Pen|Feature::Drag=>Support::Unsupported("rich pointer and drag forwarding is not implemented".into()),
            Feature::ResourceInterception=>Support::Unsupported("resources are held at construction; no dynamic interception protocol".into()),
            Feature::Downloads|Feature::Permissions|Feature::Authentication|Feature::Popups|Feature::Devtools=>Support::Unsupported("browser extension is not exposed by this retained adapter".into()),
        }));
        let report = CapabilityReport::new(
            identity,
            PresentationMode::HostDevice,
            Evidence::Constructed,
            SemanticProtocol::DocumentSnapshot,
            features,
        )?;
        Ok(Self {
            protocol: Protocol::new(scope, 256)?,
            report,
            viewport,
            document,
            core,
            dirty: true,
            visible: true,
            revision: 0,
            scene: None,
            render_dirty: true,
            rasterizer,
            commands: VecDeque::new(),
            outgoing: VecDeque::new(),
            completion: None,
            semantics: false,
            publications: PublicationTracker::new(scope),
        })
    }
    fn flush(&mut self) -> Result<()> {
        while let Some(event) = self.outgoing.front() {
            match self.protocol.emit(event.clone()) {
                Ok(()) => {
                    self.outgoing.pop_front();
                }
                Err(Error::Backpressure) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    fn admit_controls(&mut self) -> Result<()> {
        self.protocol.ensure_live()?;
        self.flush()?;
        if self.outgoing.is_empty() {
            Ok(())
        } else {
            Err(Error::Backpressure)
        }
    }
    fn invalidate_publication(&mut self) {
        // An unflushed observation belongs to the old layout. The protocol
        // retains its own reserved clearing slot for any published editor.
        self.outgoing
            .retain(|event| !matches!(event, Event::TextInput(_)));
        let _ = self.protocol.emit(Event::TextInput(None));
        self.rasterizer.suspend();
        if let Some(key) = self.publications.retire() {
            self.outgoing.push_back(Event::SemanticsRetired(key));
        }
    }
    fn prepare(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        self.scene = Some(self.document.prepare(self.viewport)?);
        self.revision = self.revision.checked_add(1).ok_or(Error::Exhausted)?;
        if self.semantics
            && let Some(projection) = self.document.session.accessibility_projection()
        {
            let publication = self.publications.publish(self.revision)?;
            self.outgoing.push_back(Event::Semantics {
                publication,
                payload: SemanticPayload::Snapshot(projection),
            });
        }
        self.outgoing.push_back(Event::TextInput(
            self.visible
                .then(|| self.document.session.text_input_state())
                .flatten(),
        ));
        self.rasterizer.suspend();
        self.dirty = false;
        self.render_dirty = true;
        Ok(())
    }
    fn execute(&mut self, command: Command) -> Result<Reply> {
        if let Command::SetSemantics(enabled) = command {
            self.invalidate_publication();
            self.semantics = enabled;
            self.dirty = true;
            self.prepare()?;
            return Ok(Reply::Done);
        }
        let changes_document = !matches!(&command, Command::Navigate { .. });
        let result = self.document.execute(command, self.viewport)?;
        if changes_document {
            self.invalidate_publication();
            self.dirty = true;
        }
        self.outgoing.extend(result.observations);
        Ok(result.reply)
    }
}

impl Surface for GenetSurface {
    fn scope(&self) -> Scope {
        self.protocol.scope()
    }
    fn capabilities(&self) -> &CapabilityReport {
        &self.report
    }
    fn set_viewport(&mut self, v: Viewport) -> Result<()> {
        self.admit_controls()?;
        let v = v.validate()?;
        if v == self.viewport {
            return Ok(());
        }
        self.viewport = v;
        self.invalidate_publication();
        self.dirty = true;
        Ok(())
    }
    fn set_visible(&mut self, visible: bool) -> Result<()> {
        self.protocol.ensure_live()?;
        if self.visible == visible {
            return Ok(());
        }
        self.invalidate_publication();
        self.visible = visible;
        self.dirty = true;
        self.document.session.set_hidden(!visible);
        Ok(())
    }
    fn input(&mut self, input: Input) -> Result<()> {
        self.protocol.ensure_live()?;
        if !self.outgoing.is_empty() {
            self.flush()?;
            if !self.outgoing.is_empty() {
                return Err(Error::Backpressure);
            }
        }
        let result = dispatch_document_input(self.document.session.as_mut(), input)?;
        self.outgoing.extend(document_input_events(result));
        self.invalidate_publication();
        self.dirty = true;
        self.flush()
    }
    fn request(&mut self, id: RequestId, command: Command) -> Result<RequestKey> {
        self.report.require(command.feature())?;
        if matches!(
            &command,
            Command::Find {
                backwards: true,
                ..
            }
        ) {
            return Err(Error::Unsupported(
                "reverse find stepping is not exposed".into(),
            ));
        }
        if let Command::Zoom(f) = &command
            && (!f.is_finite() || *f <= 0.)
        {
            return Err(Error::Invalid("zoom must be finite and positive".into()));
        }
        // Keep observation headroom. If all slots were reserved for terminal
        // events, observations that must precede completion could deadlock.
        if self.protocol.pending() >= 128 {
            return Err(Error::Backpressure);
        }
        let key = self.protocol.accept(id)?;
        self.commands.push_back((key, command));
        Ok(key)
    }
    fn semantic_action(&mut self, action: SemanticAction) -> Result<()> {
        self.admit_controls()?;
        self.publications.validate(action.publication())?;
        let SemanticAction::Document { action, .. } = action else {
            return Err(Error::Unsupported(
                "this producer exposes retained document semantics".into(),
            ));
        };
        if !self.document.session.dispatch_accessibility_action(&action) {
            return Err(Error::Stale);
        }
        self.invalidate_publication();
        self.dirty = true;
        Ok(())
    }
    fn advance(&mut self, _now: Duration) -> Result<()> {
        self.protocol.ensure_live()?;
        self.flush()?;
        if !self.outgoing.is_empty() {
            return Ok(());
        }
        if self.completion.is_none()
            && let Some((key, command)) = self.commands.pop_front()
        {
            let result = self.execute(command);
            self.completion = Some((key, result));
        }
        if self.completion.is_some() {
            // Keep observations ahead of completion even if a receiver stops draining.
            self.flush()?;
            if !self.outgoing.is_empty() {
                return Ok(());
            }
            let (key, result) = self.completion.take().unwrap();
            self.protocol.settle(key, result)?;
        }
        self.prepare()?;
        self.flush()
    }
    fn poll_event(&mut self) -> Option<Envelope> {
        self.protocol.poll()
    }
    fn retire(&mut self) -> Result<()> {
        self.commands.clear();
        self.completion = None;
        self.outgoing.clear();
        self.publications.retire();
        self.scene = None;
        self.rasterizer.suspend();
        self.protocol.retire()
    }
}
impl TextureSource for GenetSurface {
    fn render(&mut self, cx: &RenderContext<'_>, needs_frame: bool) -> Result<Rendered> {
        self.protocol.ensure_live()?;
        if cx.device != self.core.device() {
            return Err(Error::Invalid(
                "Genet core belongs to a different host device".into(),
            ));
        }
        if !self.visible {
            return Ok(Rendered::Pending);
        }
        if cx.viewport != self.viewport {
            return Err(Error::Invalid("host and producer viewports differ".into()));
        }
        if let Some(loss) = self.core.device_failure() {
            self.rasterizer.suspend();
            return Err(backend(format!("device lost: {loss:?}")));
        }
        if self.dirty {
            self.rasterizer.suspend();
        }
        if let Some(rendered) = self.rasterizer.poll(cx)? {
            if matches!(rendered, Rendered::Changed(_))
                && self.report.evidence != Evidence::Observed
            {
                self.report.evidence = Evidence::Observed;
                self.outgoing
                    .push_back(Event::CapabilitiesChanged(self.report.clone()));
            }
            return Ok(rendered);
        }
        if !self.dirty && !self.render_dirty && !needs_frame {
            return Ok(Rendered::Unchanged);
        }
        self.prepare()?;
        let scene = self
            .scene
            .as_ref()
            .ok_or_else(|| Error::Invalid("no prepared scene".into()))?;
        self.revision = self.revision.checked_add(1).ok_or(Error::Exhausted)?;
        let rendered = self.rasterizer.render(
            cx,
            scene,
            FrameStamp {
                scope: self.protocol.scope(),
                allocation_epoch: 0,
                content_revision: self.revision,
            },
        )?;
        self.render_dirty = false;
        Ok(rendered)
    }

    fn supports_transfer(&self, transfer: wgpu_cue::FrameTransfer) -> bool {
        transfer != wgpu_cue::FrameTransfer::CpuOnly
    }

    fn actual_transfer(&self) -> Option<wgpu_cue::FrameTransfer> {
        Some(wgpu_cue::FrameTransfer::GpuOnly)
    }
}
impl wgpu_cue::Engine for GenetSurface {
    fn source(&mut self) -> wgpu_cue::Source<'_> {
        wgpu_cue::Source::HostDevice(self)
    }
}
