//! Screenshots: renders a monitor off screen and copies it to the client.

use std::time::Duration;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, Offscreen,
            damage::OutputDamageTracker,
            gles::{GlesRenderbuffer, GlesRenderer},
        },
    },
    output::Output,
    utils::{Rectangle, Size, Transform},
    wayland::{
        image_copy_capture::{CaptureFailureReason, Frame, Session},
        shm::with_buffer_contents_mut,
    },
};

use crate::{state::State, wm::api::rotation_transform};

#[derive(Default)]
pub struct Captures {
    pub sessions: Vec<Session>,
    /// Requests waiting for their monitor to be drawn, and whether they want
    /// the cursor.
    pub waiting: Vec<(Output, bool, Frame)>,
}

impl Captures {
    pub fn output_removed(&mut self, output: &Output) {
        self.waiting.retain(|(o, ..)| o != output);
    }
}

impl State {
    /// Answers the screenshot requests waiting for this monitor.
    pub fn finish_captures(&mut self, renderer: &mut GlesRenderer, output: &Output) {
        let (waiting, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.captures.waiting)
            .into_iter()
            .partition(|(o, ..)| o == output);
        self.captures.waiting = rest;
        for (_, cursor, frame) in waiting {
            // The buffer is in the monitor's own orientation.
            let transform = rotation_transform(self.rotation_of(&output.name()));
            match self.capture(renderer, output, transform, cursor, &frame) {
                Ok(()) => frame.success(transform, None, Duration::from(self.clock.now())),
                Err(err) => {
                    tracing::warn!(%err, "screenshot failed");
                    frame.fail(CaptureFailureReason::Unknown);
                }
            }
        }
    }

    fn capture(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        transform: Transform,
        cursor: bool,
        frame: &Frame,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let size = output.current_mode().ok_or("output has no mode")?.size;
        let buffer_size = Size::from((size.w, size.h));
        let elements = self.elements(renderer, output, cursor);

        let mut target: GlesRenderbuffer = renderer.create_buffer(Fourcc::Argb8888, buffer_size)?;
        let mut framebuffer = renderer.bind(&mut target)?;
        OutputDamageTracker::new(size, 1.0, transform).render_output(
            renderer,
            &mut framebuffer,
            0,
            &elements,
            self.background(),
        )?;
        let mapping = renderer.copy_framebuffer(
            &framebuffer,
            Rectangle::from_size(buffer_size),
            Fourcc::Argb8888,
        )?;
        let pixels = renderer.map_texture(&mapping)?;

        with_buffer_contents_mut(&frame.buffer(), |ptr, len, data| {
            let row = size.w as usize * 4;
            let (offset, stride) = (data.offset as usize, data.stride as usize);
            if data.width != size.w
                || data.height != size.h
                || stride < row
                || offset + stride * size.h as usize > len
                || pixels.len() < row * size.h as usize
            {
                return Err("buffer does not match the output");
            }
            for (y, line) in pixels.chunks_exact(row).take(size.h as usize).enumerate() {
                // Safety: the bounds of the destination were checked above.
                unsafe {
                    std::ptr::copy_nonoverlapping(line.as_ptr(), ptr.add(offset + y * stride), row);
                }
            }
            Ok(())
        })??;
        Ok(())
    }
}
