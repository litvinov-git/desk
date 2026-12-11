//! Implementations of the Wayland protocols. All globals are created here.

mod buffers;
mod capture;
mod compositor;
mod layer;
pub mod lock;
mod seat;
mod xdg;

use smithay::{
    input::SeatState,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::WmCapabilities,
        wayland_server::DisplayHandle,
    },
    wayland::{
        compositor::CompositorState,
        cursor_shape::CursorShapeManagerState,
        dmabuf::DmabufState,
        drm_syncobj::DrmSyncobjState,
        image_capture_source::OutputCaptureSourceState,
        image_copy_capture::ImageCopyCaptureState,
        keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitState,
        output::OutputManagerState,
        pointer_constraints::PointerConstraintsState,
        pointer_gestures::PointerGesturesState,
        relative_pointer::RelativePointerManagerState,
        selection::{
            data_device::DataDeviceState, ext_data_control,
            primary_selection::PrimarySelectionState, wlr_data_control,
        },
        session_lock::SessionLockManagerState,
        shell::{
            wlr_layer::WlrLayerShellState,
            xdg::{XdgShellState, decoration::XdgDecorationState},
        },
        shm::ShmState,
        single_pixel_buffer::SinglePixelBufferState,
        viewporter::ViewporterState,
        xdg_activation::XdgActivationState,
        xdg_foreign::XdgForeignState,
    },
};

use crate::state::State;

pub struct Protocols {
    pub compositor: CompositorState,
    pub xdg_shell: XdgShellState,
    pub xdg_activation: XdgActivationState,
    pub xdg_foreign: XdgForeignState,
    pub layer_shell: WlrLayerShellState,
    pub shm: ShmState,
    pub dmabuf: DmabufState,
    /// Only where the GPU supports explicit synchronization.
    pub drm_syncobj: Option<DrmSyncobjState>,
    pub seat: SeatState<State>,
    pub data_device: DataDeviceState,
    pub primary_selection: PrimarySelectionState,
    pub wlr_data_control: wlr_data_control::DataControlState,
    pub ext_data_control: ext_data_control::DataControlState,
    pub shortcuts_inhibit: KeyboardShortcutsInhibitState,
    pub session_lock: SessionLockManagerState,
    pub output_capture_source: OutputCaptureSourceState,
    pub image_copy_capture: ImageCopyCaptureState,
}

impl Protocols {
    pub fn new(dh: &DisplayHandle) -> Self {
        // These globals need no state of ours afterwards.
        XdgDecorationState::new::<State>(dh);
        ViewporterState::new::<State>(dh);
        SinglePixelBufferState::new::<State>(dh);
        CursorShapeManagerState::new::<State>(dh);
        OutputManagerState::new_with_xdg_output::<State>(dh);
        RelativePointerManagerState::new::<State>(dh);
        PointerConstraintsState::new::<State>(dh);
        PointerGesturesState::new::<State>(dh);

        let primary_selection = PrimarySelectionState::new::<State>(dh);
        let wlr_data_control = wlr_data_control::DataControlState::new::<State, _>(
            dh,
            Some(&primary_selection),
            |_| true,
        );
        let ext_data_control = ext_data_control::DataControlState::new::<State, _>(
            dh,
            Some(&primary_selection),
            |_| true,
        );

        Self {
            compositor: CompositorState::new::<State>(dh),
            xdg_shell: XdgShellState::new_with_capabilities::<State>(
                dh,
                [WmCapabilities::Fullscreen],
            ),
            xdg_activation: XdgActivationState::new::<State>(dh),
            xdg_foreign: XdgForeignState::new::<State>(dh),
            layer_shell: WlrLayerShellState::new::<State>(dh),
            shm: ShmState::new::<State>(dh, vec![]),
            dmabuf: DmabufState::new(),
            drm_syncobj: None,
            seat: SeatState::new(),
            data_device: DataDeviceState::new::<State>(dh),
            primary_selection,
            wlr_data_control,
            ext_data_control,
            shortcuts_inhibit: KeyboardShortcutsInhibitState::new::<State>(dh),
            session_lock: SessionLockManagerState::new::<State, _>(dh, |_| true),
            output_capture_source: OutputCaptureSourceState::new::<State>(dh),
            image_copy_capture: ImageCopyCaptureState::new::<State>(dh),
        }
    }
}

smithay::delegate_dispatch2!(State);
