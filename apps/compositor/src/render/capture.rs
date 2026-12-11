//! Screenshots and screen sharing: renders a monitor off screen and copies it
//! to the client. While the monitor does not change, frames are repeated from a
//! copy at a lower rate and the GPU is left alone.
use std::{cell::RefCell, time::Duration};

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
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Physical, Rectangle, Size, Transform},
    wayland::{
        image_copy_capture::{CaptureFailureReason, Frame, Session, SessionRef},
        shm::with_buffer_contents_mut,
    },
};

use super::Element;
use crate::{state::State, wm::api::rotation_transform};

/// How long a request for an unchanged monitor is held. It can't be held much
/// longer: xdg-desktop-portal-wlr gets itself disconnected if a viewer pauses
/// and resumes the stream while a frame is outstanding.
const REPEAT_AFTER: Duration = Duration::from_millis(33);

/// What a session was last sent, kept on the session.
type Sent = RefCell<Option<LastFrame>>;

struct LastFrame {
    tracker: OutputDamageTracker,
    size: Size<i32, Physical>,
    transform: Transform,
    pixels: Vec<u8>,
}

/// A frame a client is waiting for.
pub struct Request {
    pub session: SessionRef,
    pub output: Output,
    pub cursor: bool,
    pub frame: Frame,
    /// The monitor was looked at and the session already has what it shows.
    pub unchanged: bool,
}

#[derive(Default)]
pub struct Captures {
    pub sessions: Vec<Session>,
    /// Requests waiting for their monitor to be drawn or to change.
    pub waiting: Vec<Request>,
    /// Set while unchanged requests are due to be answered.
    repeat_timer: bool,
}

impl Captures {
    pub fn output_removed(&mut self, output: &Output) {
        self.waiting.retain(|r| r.output != *output);
    }

    pub fn session_destroyed(&mut self, session: &SessionRef) {
        self.sessions.retain(|s| **s != *session);
        self.waiting.retain(|r| r.session != *session);
    }
}

fn sent(session: &SessionRef) -> Option<&Sent> {
    session.user_data().insert_if_missing(Sent::default);
    session.user_data().get::<Sent>()
}

/// Whether a session would see something it has not been sent.
fn changed(
    session: &SessionRef,
    size: Size<i32, Physical>,
    transform: Transform,
    elements: &[Element],
) -> bool {
    let Some(mut sent) = sent(session).map(|sent| sent.borrow_mut()) else {
        return true;
    };
    // Starts over, with everything new, if the monitor was resized or turned.
    if !matches!(&*sent, Some(l) if l.size == size && l.transform == transform) {
        *sent = Some(LastFrame {
            tracker: OutputDamageTracker::new(size, 1.0, transform),
            size,
            transform,
            pixels: Vec::new(),
        });
    }
    sent.as_mut().is_none_or(|last| {
        // An age of one compares against the previous call.
        let damaged = !matches!(last.tracker.damage_output(1, elements), Ok((None, _)));
        damaged || last.pixels.is_empty()
    })
}

/// Hands a frame the session's copy of the monitor.
fn deliver(frame: Frame, session: &SessionRef, time: Duration) {
    let copied = sent(session)
        .and_then(|sent| sent.borrow().as_ref().map(|last| copy_to(&frame, last)))
        .unwrap_or(Err("nothing was captured".into()));
    match copied {
        Ok(()) => {
            let transform = sent(session).and_then(|s| s.borrow().as_ref().map(|l| l.transform));
            frame.success(transform.unwrap_or(Transform::Normal), None, time);
        }
        Err(err) => {
            tracing::warn!(%err, "screenshot failed");
            frame.fail(CaptureFailureReason::Unknown);
        }
    }
}

fn copy_to(frame: &Frame, last: &LastFrame) -> Result<(), Box<dyn std::error::Error>> {
    let (size, pixels) = (last.size, &last.pixels);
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

impl State {
    /// Looks at this monitor for the capture requests waiting on it, and answers
    /// those that have something new to see.
    pub fn finish_captures(&mut self, renderer: &mut GlesRenderer, output: &Output) {
        let (requests, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.captures.waiting)
            .into_iter()
            .partition(|r| r.output == *output);
        self.captures.waiting = rest;
        // The buffer is in the monitor's own orientation.
        let transform = rotation_transform(self.rotation_of(&output.name()));
        for mut request in requests {
            let Some(mode) = output.current_mode() else {
                request.frame.fail(CaptureFailureReason::Unknown);
                continue;
            };
            let elements = self.elements(renderer, output, request.cursor);
            if !changed(&request.session, mode.size, transform, &elements) {
                request.unchanged = true;
                self.captures.waiting.push(request);
                self.repeat_later();
                continue;
            }
            match self.capture(renderer, mode.size, transform, &elements) {
                Ok(pixels) => {
                    if let Some(sent) = sent(&request.session)
                        && let Some(last) = sent.borrow_mut().as_mut()
                    {
                        last.pixels = pixels;
                    }
                    let time = Duration::from(self.clock.now());
                    deliver(request.frame, &request.session, time);
                }
                Err(err) => {
                    tracing::warn!(%err, "screenshot failed");
                    request.frame.fail(CaptureFailureReason::Unknown);
                }
            }
        }
    }

    /// Answers the unchanged requests with a repeat, a little later.
    fn repeat_later(&mut self) {
        if self.captures.repeat_timer {
            return;
        }
        let timer = Timer::from_duration(REPEAT_AFTER);
        let inserted = self.loop_handle.insert_source(timer, |_, _, state| {
            state.captures.repeat_timer = false;
            let time = Duration::from(state.clock.now());
            let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut state.captures.waiting)
                .into_iter()
                .partition(|r| r.unchanged);
            state.captures.waiting = rest;
            for request in due {
                deliver(request.frame, &request.session, time);
            }
            TimeoutAction::Drop
        });
        self.captures.repeat_timer = inserted.is_ok();
    }

    /// Renders a monitor into memory.
    fn capture(
        &mut self,
        renderer: &mut GlesRenderer,
        size: Size<i32, Physical>,
        transform: Transform,
        elements: &[Element],
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let buffer_size = Size::from((size.w, size.h));
        let mut target: GlesRenderbuffer = renderer.create_buffer(Fourcc::Argb8888, buffer_size)?;
        let mut framebuffer = renderer.bind(&mut target)?;
        OutputDamageTracker::new(size, 1.0, transform).render_output(
            renderer,
            &mut framebuffer,
            0,
            elements,
            self.background(),
        )?;
        let mapping = renderer.copy_framebuffer(
            &framebuffer,
            Rectangle::from_size(buffer_size),
            Fourcc::Argb8888,
        )?;
        Ok(renderer.map_texture(&mapping)?.to_vec())
    }
}
