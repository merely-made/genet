#![allow(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_subcompositor::WlSubcompositor;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};

use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1;
use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_v1::WpAlphaModifierV1;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use crate::compositor_wayland::dmabuf::{BufferSlotUserData, WaylandAdvertised};
use crate::compositor_wayland::errors::BackendError;

pub struct WaylandGlobals {
    pub compositor: std::mem::ManuallyDrop<WlCompositor>,
    pub subcompositor: std::mem::ManuallyDrop<WlSubcompositor>,
    pub dmabuf: std::mem::ManuallyDrop<ZwpLinuxDmabufV1>,
    pub viewporter: std::mem::ManuallyDrop<WpViewporter>,
    pub alpha_modifier: Option<std::mem::ManuallyDrop<WpAlphaModifierV1>>,
}

pub struct WaylandState {
    pub globals: WaylandGlobals,
    pub parent_surface: std::mem::ManuallyDrop<WlSurface>,

    pub advertised: WaylandAdvertised,
    pub dispatch_state: DispatchState,
    pub queue_handle: QueueHandle<DispatchState>,

    pub event_queue: EventQueue<DispatchState>,
    pub connection: std::mem::ManuallyDrop<Connection>,
}

pub struct DispatchState {
    pub advertised: Arc<Mutex<WaylandAdvertised>>,
}

impl WaylandState {
    pub unsafe fn new(
        display: *mut c_void,
        parent_surface_ptr: *mut c_void,
    ) -> Result<Self, BackendError> {
        if display.is_null() {
            return Err(BackendError::NullDisplay);
        }
        if parent_surface_ptr.is_null() {
            return Err(BackendError::NullSurface);
        }

        let backend = Backend::from_foreign_display(display.cast());
        let connection = Connection::from_backend(backend);

        let advertised = Arc::new(Mutex::new(WaylandAdvertised::new()));
        let dispatch_state = DispatchState {
            advertised: advertised.clone(),
        };

        let (globals, event_queue) = registry_queue_init::<DispatchState>(&connection)
            .map_err(|e| BackendError::Wayland(format!("registry_queue_init: {e}")))?;
        let queue_handle = event_queue.handle();

        let compositor: WlCompositor = globals
            .bind(&queue_handle, 4..=6, ())
            .map_err(|e| BackendError::Wayland(format!("bind wl_compositor: {e}")))?;
        let subcompositor: WlSubcompositor = globals
            .bind(&queue_handle, 1..=1, ())
            .map_err(|e| BackendError::Wayland(format!("bind wl_subcompositor: {e}")))?;
        let dmabuf: ZwpLinuxDmabufV1 = globals
            .bind(&queue_handle, 3..=4, ())
            .map_err(|_| BackendError::MissingGlobal("zwp_linux_dmabuf_v1"))?;
        let viewporter: WpViewporter = globals
            .bind(&queue_handle, 1..=1, ())
            .map_err(|_| BackendError::MissingGlobal("wp_viewporter"))?;
        let alpha_modifier: Option<WpAlphaModifierV1> = globals.bind(&queue_handle, 1..=1, ()).ok();

        let bound_globals = WaylandGlobals {
            compositor: std::mem::ManuallyDrop::new(compositor),
            subcompositor: std::mem::ManuallyDrop::new(subcompositor),
            dmabuf: std::mem::ManuallyDrop::new(dmabuf),
            viewporter: std::mem::ManuallyDrop::new(viewporter),
            alpha_modifier: alpha_modifier.map(std::mem::ManuallyDrop::new),
        };

        let parent_surface = wayland_client_adopt_surface(&connection, parent_surface_ptr)
            .map_err(|e| BackendError::Wayland(format!("adopt parent wl_surface: {e}")))?;

        let mut state = Self {
            globals: bound_globals,
            parent_surface: std::mem::ManuallyDrop::new(parent_surface),
            advertised: WaylandAdvertised::new(),
            dispatch_state,
            queue_handle,
            event_queue,
            connection: std::mem::ManuallyDrop::new(connection),
        };

        state
            .event_queue
            .roundtrip(&mut state.dispatch_state)
            .map_err(|e| BackendError::Wayland(format!("roundtrip(initial): {e}")))?;
        state.advertised = state
            .dispatch_state
            .advertised
            .lock()
            .expect("advertised mutex poisoned")
            .clone();

        Ok(state)
    }

    pub fn dispatch_pending(&mut self) -> Result<(), BackendError> {
        self.event_queue
            .dispatch_pending(&mut self.dispatch_state)
            .map_err(|e| BackendError::Wayland(format!("dispatch_pending: {e}")))?;
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), BackendError> {
        self.connection
            .flush()
            .map_err(|e| BackendError::Wayland(format!("flush: {e}")))?;
        Ok(())
    }
}

unsafe fn wayland_client_adopt_surface(
    connection: &Connection,
    raw: *mut c_void,
) -> Result<WlSurface, String> {
    let id = ObjectId::from_ptr(WlSurface::interface(), raw.cast())
        .map_err(|e| format!("ObjectId::from_ptr: {e:?}"))?;
    let surface =
        WlSurface::from_id(connection, id).map_err(|e| format!("WlSurface::from_id: {e:?}"))?;
    Ok(surface)
}

macro_rules! noop_dispatch {
    ($proxy:ty) => {
        impl Dispatch<$proxy, ()> for DispatchState {
            fn event(
                _: &mut Self,
                _: &$proxy,
                _: <$proxy as Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    };
}

noop_dispatch!(WlCompositor);
noop_dispatch!(WlRegion);
noop_dispatch!(WlSubcompositor);
noop_dispatch!(WlSubsurface);
noop_dispatch!(WpViewporter);
noop_dispatch!(WpViewport);
noop_dispatch!(WpAlphaModifierV1);
noop_dispatch!(WpAlphaModifierSurfaceV1);
noop_dispatch!(WlSurface);
noop_dispatch!(ZwpLinuxBufferParamsV1);

impl Dispatch<WlRegistry, GlobalListContents> for DispatchState {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for DispatchState {
    fn event(
        state: &mut Self,
        _: &ZwpLinuxDmabufV1,
        event: <ZwpLinuxDmabufV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::Event;
        match event {
            Event::Format { format: _ } => {
            },
            Event::Modifier {
                format,
                modifier_hi,
                modifier_lo,
            } => {
                let modifier = ((modifier_hi as u64) << 32) | (modifier_lo as u64);
                state
                    .advertised
                    .lock()
                    .expect("advertised mutex poisoned")
                    .push((format, modifier));
            },
            _ => {},
        }
    }
}

impl Dispatch<WlBuffer, BufferSlotUserData> for DispatchState {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        event: <WlBuffer as Proxy>::Event,
        user_data: &BufferSlotUserData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_client::protocol::wl_buffer::Event;
        if matches!(event, Event::Release) {
            let mut g = user_data
                .in_flight
                .lock()
                .expect("in_flight mutex poisoned");
            *g = false;
        }
    }
}

impl Drop for WaylandState {
    fn drop(&mut self) {
    }
}
