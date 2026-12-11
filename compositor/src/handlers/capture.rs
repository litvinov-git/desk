//! Screenshots through ext-image-copy-capture (used by grim). Only whole
//! outputs can be captured. While locked only the lock screen is captured.

use smithay::{
    output::{Output, WeakOutput},
    reexports::wayland_server::protocol::wl_shm,
    utils::Size,
    wayland::{
        image_capture_source::{
            ImageCaptureSource, ImageCaptureSourceHandler, OutputCaptureSourceHandler,
            OutputCaptureSourceState,
        },
        image_copy_capture::{
            BufferConstraints, CaptureFailureReason, Frame, ImageCopyCaptureHandler,
            ImageCopyCaptureState, Session, SessionRef,
        },
    },
};

use crate::{render::capture::Request, state::State};

impl ImageCaptureSourceHandler for State {}

impl OutputCaptureSourceHandler for State {
    fn output_capture_source_state(&mut self) -> &mut OutputCaptureSourceState {
        &mut self.protocols.output_capture_source
    }

    fn output_source_created(&mut self, source: ImageCaptureSource, output: &Output) {
        source.user_data().insert_if_missing(|| output.downgrade());
    }
}

fn source_output(source: &ImageCaptureSource) -> Option<Output> {
    source.user_data().get::<WeakOutput>()?.upgrade()
}

impl ImageCopyCaptureHandler for State {
    fn image_copy_capture_state(&mut self) -> &mut ImageCopyCaptureState {
        &mut self.protocols.image_copy_capture
    }

    fn capture_constraints(&mut self, source: &ImageCaptureSource) -> Option<BufferConstraints> {
        let mode = source_output(source)?.current_mode()?;
        Some(BufferConstraints {
            size: Size::from((mode.size.w, mode.size.h)),
            shm: vec![wl_shm::Format::Xrgb8888, wl_shm::Format::Argb8888],
            dma: None,
        })
    }

    fn new_session(&mut self, session: Session) {
        if let Some(constraints) = self.capture_constraints(&session.source()) {
            session.update_constraints(constraints);
            self.captures.sessions.push(session);
        }
    }

    fn session_destroyed(&mut self, session: SessionRef) {
        self.captures.session_destroyed(&session);
    }

    fn frame(&mut self, session: &SessionRef, frame: Frame) {
        match source_output(&session.source()) {
            Some(output) => {
                self.captures.waiting.push(Request {
                    session: session.clone(),
                    output,
                    cursor: session.draw_cursor(),
                    frame,
                    unchanged: false,
                });
                self.needs_redraw = true;
            }
            None => frame.fail(CaptureFailureReason::Unknown),
        }
    }
}
