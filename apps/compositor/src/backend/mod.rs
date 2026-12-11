//! Where we draw to and read input from: the hardware, or a window.

pub mod udev;
pub mod winit;

use smithay::{
    backend::renderer::{ImportDma, ImportMemWl, gles::GlesRenderer},
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::rustix::fs::Dev,
    utils::Transform,
    wayland::dmabuf::DmabufFeedbackBuilder,
};

use crate::state::State;

pub enum Backend {
    Udev(Box<udev::Udev>),
    Winit(Box<winit::Winit>),
}

impl Backend {
    pub fn renderer(&mut self) -> &mut GlesRenderer {
        match self {
            Backend::Udev(udev) => &mut udev.renderer,
            Backend::Winit(winit) => winit.backend.renderer(),
        }
    }
}

fn new_output(
    name: String,
    size_mm: (i32, i32),
    subpixel: Subpixel,
    mode: Mode,
    transform: Transform,
) -> Output {
    let unknown = || "unknown".to_string();
    let output = Output::new(
        name,
        PhysicalProperties {
            size: size_mm.into(),
            subpixel,
            make: unknown(),
            model: unknown(),
            serial_number: unknown(),
        },
    );
    output.set_preferred(mode);
    output.change_current_state(Some(mode), Some(transform), None, None);
    output
}

impl State {
    /// Advertises the buffer formats of the renderer.
    fn advertise_formats(&mut self, renderer: &GlesRenderer, device: Option<Dev>) {
        self.protocols.shm.update_formats(renderer.shm_formats());
        let formats = renderer.dmabuf_formats();
        let feedback = device.and_then(|device| {
            DmabufFeedbackBuilder::new(device, formats.clone())
                .build()
                .ok()
        });
        let dmabuf = &mut self.protocols.dmabuf;
        match feedback {
            Some(feedback) => {
                dmabuf
                    .create_global_with_default_feedback::<State>(&self.display_handle, &feedback);
            }
            None => {
                dmabuf.create_global::<State>(&self.display_handle, formats);
            }
        }
    }
}
