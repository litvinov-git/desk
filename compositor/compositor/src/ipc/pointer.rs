//! The pointer commands of the `input` scope. They go to clients like a mouse's
//! events, but not through the compositor's bindings, and a drag is paced so
//! that programs see the whole way. The user's own hand wins: any physical
//! input, a lock or a prompt stops a drag and lets the button go.

use std::time::{Duration, Instant};

use protocol::{Button, ErrorCode, Reply, Scope};
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, InputTime},
    input::pointer::{AxisFrame, ButtonEvent},
    reexports::calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::pointer_constraints::with_pointer_constraint,
};

use super::control::window_id;
use crate::state::State;

/// Input requests allowed at once, and how many come back each second.
const BURST: f64 = 2000.0;
const PER_SECOND: f64 = 200.0;
/// A drag moves at most this far, this often.
const STEP: f64 = 8.0;
const PACE: Duration = Duration::from_millis(8);
const MAX_POINTS: usize = 512;
/// Longest drag, in steps: about half a minute.
const MAX_STEPS: usize = 4000;
const MAX_NOTCHES: i32 = 50;

/// A token bucket over all injected input.
pub(super) struct Budget {
    left: f64,
    at: Instant,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            left: BURST,
            at: Instant::now(),
        }
    }
}

impl Budget {
    fn spend(&mut self, cost: u32, now: Instant) -> bool {
        let back = now.saturating_duration_since(self.at).as_secs_f64() * PER_SECOND;
        self.left = (self.left + back).min(BURST);
        self.at = now;
        let enough = self.left >= f64::from(cost);
        if enough {
            self.left -= f64::from(cost);
        }
        enough
    }
}

/// The drag under way.
pub(super) struct Drag {
    client: u64,
    request: u64,
    button: u32,
    window: Option<u64>,
    /// Where the pointer goes after the press, one per tick.
    path: Vec<Point<f64, Logical>>,
    next: usize,
    /// The timer, until it drops itself.
    token: Option<RegistrationToken>,
}

fn code(button: Button) -> u32 {
    match button {
        Button::Left => 0x110,
        Button::Right => 0x111,
        Button::Middle => 0x112,
    }
}

/// The way through `points` in steps of at most `STEP`, without the first one;
/// none if it is too long.
fn path(points: &[Point<f64, Logical>]) -> Option<Vec<Point<f64, Logical>>> {
    let mut path = Vec::new();
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let delta = to - from;
        let steps = (delta.x.hypot(delta.y) / STEP).ceil().max(1.0);
        if steps > (MAX_STEPS - path.len()) as f64 {
            return None;
        }
        let steps = steps as usize;
        path.extend((1..=steps).map(|i| {
            let t = i as f64 / steps as f64;
            Point::from((from.x + delta.x * t, from.y + delta.y * t))
        }));
    }
    Some(path)
}

impl State {
    pub(super) fn ipc_spend(&mut self, id: u64, cost: u32) -> Result<(), Reply> {
        if self.ipc.budget.spend(cost, Instant::now()) {
            Ok(())
        } else {
            Err(Reply::err(
                id,
                ErrorCode::Failed,
                "too much input, slow down",
            ))
        }
    }

    /// What every pointer command checks before anything moves.
    fn ipc_may_point(&mut self, client: u64, id: u64, cost: u32) -> Result<(), Reply> {
        self.ipc_need(client, id, Some(Scope::Input))?;
        let busy = |msg| Err(Reply::err(id, ErrorCode::Failed, msg));
        if self.prompting() {
            return busy("a password prompt is open");
        }
        if self.ipc.drag.is_some() {
            return busy("a drag is under way");
        }
        if !self.input.buttons.is_empty() || self.input.drag.is_some() {
            return busy("the user is holding a mouse button");
        }
        let pointer = self.pointer.clone();
        let mut constrained = false;
        if let Some((surface, _)) = self.surface_under(pointer.current_location()) {
            with_pointer_constraint(&surface, &pointer, |c| {
                constrained = c.is_some_and(|c| c.is_active());
            });
        }
        if constrained {
            return busy("a program has locked or confined the pointer");
        }
        self.ipc_spend(id, cost)
    }

    /// The global point meant, if it is on a monitor, or on the window named.
    fn ipc_point(
        &self,
        id: u64,
        (x, y): (i32, i32),
        window: Option<u64>,
    ) -> Result<Point<f64, Logical>, Reply> {
        let fail = |code, msg: &str| Reply::err(id, code, msg);
        let Some(window) = window else {
            let at = Point::from((f64::from(x), f64::from(y)));
            return match self.monitor_at(at) {
                Some(_) => Ok(at),
                None => Err(fail(ErrorCode::BadArguments, "no monitor at that point")),
            };
        };
        let placed = (0..self.outputs.len())
            .flat_map(|monitor| self.visible(monitor))
            .find(|p| window_id(&p.window) == window);
        let Some(placed) = placed else {
            return Err(fail(ErrorCode::NotFound, "no such window on a monitor"));
        };
        let area = placed.content();
        if x < 0 || y < 0 || x >= area.size.w || y >= area.size.h {
            return Err(fail(ErrorCode::BadArguments, "outside the window"));
        }
        let at = (area.loc + Point::from((x, y))).to_f64();
        match self.window_under(at) {
            Some(under) if under == placed.window => Ok(at),
            _ => Err(fail(ErrorCode::Failed, "something covers that point")),
        }
    }

    fn inject_motion(&mut self, to: Point<f64, Logical>) {
        self.pointer_used();
        self.on_motion(to);
    }

    fn inject_button(&mut self, button: u32, state: ButtonState) {
        let pointer = self.pointer.clone();
        if state == ButtonState::Pressed && !pointer.is_grabbed() {
            self.click_focus(pointer.current_location());
        }
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state,
                serial: SERIAL_COUNTER.next_serial(),
                time: InputTime::now(),
            },
        );
        pointer.frame(self);
    }

    pub(super) fn ipc_pointer_move(
        &mut self,
        client: u64,
        id: u64,
        at: (i32, i32),
        window: Option<u64>,
    ) -> Reply {
        let checked = self
            .ipc_may_point(client, id, 1)
            .and_then(|()| self.ipc_point(id, at, window));
        match checked {
            Ok(at) => {
                self.inject_motion(at);
                Reply::done(id)
            }
            Err(reply) => reply,
        }
    }

    pub(super) fn ipc_click(
        &mut self,
        client: u64,
        id: u64,
        at: (i32, i32),
        button: Button,
        count: u8,
        window: Option<u64>,
    ) -> Reply {
        if !(1..=3).contains(&count) {
            return Reply::err(id, ErrorCode::BadArguments, "a count of 1 to 3");
        }
        let checked = self
            .ipc_may_point(client, id, count.into())
            .and_then(|()| self.ipc_point(id, at, window));
        let at = match checked {
            Ok(at) => at,
            Err(reply) => return reply,
        };
        self.cancel_super_tap();
        self.inject_motion(at);
        for _ in 0..count {
            self.inject_button(code(button), ButtonState::Pressed);
            self.inject_button(code(button), ButtonState::Released);
        }
        Reply::done(id)
    }

    pub(super) fn ipc_scroll(
        &mut self,
        client: u64,
        id: u64,
        at: (i32, i32),
        (dx, dy): (i32, i32),
        window: Option<u64>,
    ) -> Reply {
        let ok = |n: i32| (-MAX_NOTCHES..=MAX_NOTCHES).contains(&n);
        if !ok(dx) || !ok(dy) || (dx, dy) == (0, 0) {
            return Reply::err(id, ErrorCode::BadArguments, "1 to 50 notches");
        }
        let checked = self
            .ipc_may_point(client, id, 1)
            .and_then(|()| self.ipc_point(id, at, window));
        let at = match checked {
            Ok(at) => at,
            Err(reply) => return reply,
        };
        self.cancel_super_tap();
        self.inject_motion(at);
        let mut frame = AxisFrame::new(InputTime::now()).source(AxisSource::Wheel);
        for (axis, notches) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
            if notches != 0 {
                frame = frame
                    .value(axis, f64::from(notches) * 15.0)
                    .v120(axis, notches * 120);
            }
        }
        let pointer = self.pointer.clone();
        pointer.axis(self, frame);
        pointer.frame(self);
        Reply::done(id)
    }

    /// Presses now and answers, with `None`, once the drag has ended.
    pub(super) fn ipc_drag(
        &mut self,
        client: u64,
        id: u64,
        points: Vec<[i32; 2]>,
        button: Button,
        window: Option<u64>,
    ) -> Option<Reply> {
        self.ipc_drag_start(client, id, points, button, window)
            .err()
    }

    fn ipc_drag_start(
        &mut self,
        client: u64,
        id: u64,
        points: Vec<[i32; 2]>,
        button: Button,
        window: Option<u64>,
    ) -> Result<(), Reply> {
        let bad = |msg| Reply::err(id, ErrorCode::BadArguments, msg);
        if !(2..=MAX_POINTS).contains(&points.len()) {
            return Err(bad("2 to 512 points"));
        }
        self.ipc_may_point(client, id, 1)?;
        // With a window, only the start must be uncovered: the press keeps the
        // pointer on it, so the others only need to be inside.
        let points = match window {
            Some(window) => self.ipc_window_points(id, &points, window)?,
            None => points
                .iter()
                .map(|&[x, y]| self.ipc_point(id, (x, y), None))
                .collect::<Result<Vec<_>, _>>()?,
        };
        let Some(path) = path(&points) else {
            return Err(bad("the drag is too long"));
        };
        self.cancel_super_tap();
        self.inject_motion(points[0]);
        self.inject_button(code(button), ButtonState::Pressed);
        let timer = self
            .loop_handle
            .insert_source(Timer::from_duration(PACE), |_, _, state| {
                if state.ipc_drag_step() {
                    TimeoutAction::ToDuration(PACE)
                } else {
                    TimeoutAction::Drop
                }
            });
        let Ok(token) = timer else {
            self.inject_button(code(button), ButtonState::Released);
            return Err(Reply::err(id, ErrorCode::Failed, "cannot pace the drag"));
        };
        self.ipc.drag = Some(Drag {
            client,
            request: id,
            button: code(button),
            window,
            path,
            next: 0,
            token: Some(token),
        });
        Ok(())
    }

    fn ipc_window_points(
        &self,
        id: u64,
        points: &[[i32; 2]],
        window: u64,
    ) -> Result<Vec<Point<f64, Logical>>, Reply> {
        let [x, y] = points[0];
        let start = self.ipc_point(id, (x, y), Some(window))?;
        let size = (0..self.outputs.len())
            .flat_map(|monitor| self.visible(monitor))
            .find(|p| window_id(&p.window) == window)
            .map(|p| p.content().size);
        points
            .iter()
            .map(|&[px, py]| match size {
                Some(size) if px >= 0 && py >= 0 && px < size.w && py < size.h => {
                    Ok(start + Point::from((f64::from(px - x), f64::from(py - y))))
                }
                _ => Err(Reply::err(
                    id,
                    ErrorCode::BadArguments,
                    "outside the window",
                )),
            })
            .collect()
    }

    /// One tick of the drag; false when there is nothing left to do.
    fn ipc_drag_step(&mut self) -> bool {
        let Some(drag) = &self.ipc.drag else {
            return false;
        };
        let (client, id, window) = (drag.client, drag.request, drag.window);
        let to = drag.path.get(drag.next).copied();
        let gone = window.is_some()
            && !(0..self.outputs.len())
                .flat_map(|monitor| self.visible(monitor))
                .any(|p| Some(window_id(&p.window)) == window);
        let end = if self.ipc_need(client, id, Some(Scope::Input)).is_err() {
            Some(Err("the grant ended"))
        } else if gone {
            Some(Err("the window is no longer shown"))
        } else {
            match to {
                Some(to) => {
                    self.inject_motion(to);
                    if let Some(drag) = &mut self.ipc.drag {
                        drag.next += 1;
                    }
                    None
                }
                None => Some(Ok(())),
            }
        };
        let Some(end) = end else {
            return true;
        };
        if let Some(drag) = &mut self.ipc.drag {
            // The timer is dropped by what this returns.
            drag.token = None;
        }
        self.ipc_drag_end(end);
        false
    }

    /// Lets the button go and answers the request.
    fn ipc_drag_end(&mut self, result: Result<(), &str>) {
        let Some(mut drag) = self.ipc.drag.take() else {
            return;
        };
        if let Some(token) = drag.token.take() {
            self.loop_handle.remove(token);
        }
        self.inject_button(drag.button, ButtonState::Released);
        let reply = match result {
            Ok(()) => Reply::done(drag.request),
            Err(why) => Reply::err(drag.request, ErrorCode::Failed, format!("stopped: {why}")),
        };
        self.ipc_send(drag.client, &reply);
    }

    /// Stops an injected drag, if one is under way.
    pub fn cancel_drag(&mut self, why: &str) {
        self.ipc_drag_end(Err(why));
    }

    /// Whoever asked for the drag is gone.
    pub(super) fn ipc_drag_client_gone(&mut self, client: u64) {
        if self.ipc.drag.as_ref().is_some_and(|d| d.client == client) {
            self.cancel_drag("the requester left");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_keeps_its_corners_and_short_steps() {
        let points: Vec<Point<f64, Logical>> = [(0.0, 0.0), (20.0, 0.0), (20.0, 3.0), (20.0, 3.0)]
            .map(Point::from)
            .to_vec();
        let path = path(&points).unwrap();
        assert_eq!(path.len(), 5);
        assert_eq!(path[2], points[1]);
        assert_eq!(path[4], points[3]);
    }

    #[test]
    fn a_path_has_an_end() {
        let far: Vec<Point<f64, Logical>> = [(0.0, 0.0), (1e9, 0.0)].map(Point::from).to_vec();
        assert!(path(&far).is_none());
    }

    #[test]
    fn the_budget_runs_out_and_comes_back() {
        let mut budget = Budget::default();
        let start = budget.at;
        assert!(budget.spend(BURST as u32, start));
        assert!(!budget.spend(1, start));
        assert!(budget.spend(100, start + Duration::from_secs(1)));
    }
}
