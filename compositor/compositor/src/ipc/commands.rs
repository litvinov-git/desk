//! What requests do. Everything here goes through what a key or the
//! configuration could do already; nothing is added that they could not.

use protocol::{
    Action as Wire, Command, Direction as WireDirection, ErrorCode, Focused, Hello,
    Mode as WireMode, Monitor, Reply, Request, VERSION, WindowArea, Workspace,
};

use super::snapshot::Snapshot;
use crate::{
    api::{self, Api},
    model::layout::{Direction, Mode},
    settings::Action,
    state::State,
};

pub fn from_api(event: &api::Event) -> protocol::Event {
    match event {
        api::Event::MonitorAdded { name } => protocol::Event::MonitorAdded { name: name.clone() },
        api::Event::MonitorRemoved { name } => {
            protocol::Event::MonitorRemoved { name: name.clone() }
        }
        api::Event::Switch { switch, on } => protocol::Event::Switch {
            switch: match switch {
                api::Switch::Lid => protocol::Switch::Lid,
                api::Switch::TabletMode => protocol::Switch::TabletMode,
            },
            on: *on,
        },
    }
}

fn wire_mode(mode: Mode) -> WireMode {
    match mode {
        Mode::Dwindle => WireMode::Dwindle,
        Mode::Monocle => WireMode::Monocle,
    }
}

fn direction(direction: WireDirection) -> Direction {
    match direction {
        WireDirection::Left => Direction::Left,
        WireDirection::Right => Direction::Right,
        WireDirection::Up => Direction::Up,
        WireDirection::Down => Direction::Down,
    }
}

impl State {
    /// The reply, unless it has to wait for the user.
    pub(super) fn ipc_command(&mut self, client: u64, request: Request) -> Option<Reply> {
        let id = request.id;
        let reply = match request.command {
            Command::Hello { v } if v != VERSION => Reply::err(
                id,
                ErrorCode::UnsupportedVersion,
                format!("this speaks version {VERSION}"),
            ),
            Command::Hello { .. } => Reply::ok(
                id,
                &Hello {
                    v: VERSION,
                    name: "compositor".into(),
                },
            ),
            Command::Monitors => Reply::ok(id, &self.ipc_monitors()),
            Command::Workspaces => Reply::ok(id, &self.ipc_workspaces()),
            Command::Focused => Reply::ok(id, &self.ipc_focused()),
            Command::WindowAreas => Reply::ok(id, &self.ipc_window_areas()),
            Command::Locked => Reply::ok(id, &self.lock.is_locked()),
            Command::Run { action } => self.ipc_run(id, action),
            Command::Lock => {
                self.lock_screen();
                Reply::done(id)
            }
            Command::MonitorEnable { name, enabled } => {
                if !self.ipc_has_monitor(&name) {
                    return Some(not_found(id, "monitor", &name));
                }
                Api::set_monitor_enabled(self, &name, enabled);
                Reply::done(id)
            }
            Command::MonitorRotate { name, rotation } => {
                if rotation > 3 {
                    return Some(Reply::err(
                        id,
                        ErrorCode::BadArguments,
                        "rotation is 0 to 3",
                    ));
                }
                if !self.ipc_has_monitor(&name) {
                    return Some(not_found(id, "monitor", &name));
                }
                Api::set_monitor_rotation(self, &name, rotation);
                Reply::done(id)
            }
            Command::Grants
            | Command::Grant { .. }
            | Command::Delegate { .. }
            | Command::Revoke { .. }
            | Command::Can { .. }
            | Command::Windows
            | Command::FocusWindow { .. }
            | Command::CloseWindow { .. }
            | Command::MoveWindow { .. }
            | Command::Spawn { .. }
            | Command::Key { .. }
            | Command::PointerMove { .. }
            | Command::Click { .. }
            | Command::Scroll { .. }
            | Command::Drag { .. } => {
                return self.ipc_control(
                    client,
                    Request {
                        id,
                        command: request.command,
                    },
                );
            }
            Command::Subscribe { events } => {
                let Some(subscriber) = self.ipc.clients.get_mut(&client) else {
                    return Some(Reply::err(id, ErrorCode::Failed, "gone"));
                };
                subscriber.events = events.into_iter().collect();
                // The picture changes are measured against starts now, so
                // nothing that happens from here on is missed.
                if self.ipc.snapshot.is_none() && self.ipc.has_subscribers() {
                    self.ipc.snapshot = Some(self.ipc_snapshot());
                }
                Reply::done(id)
            }
        };
        Some(reply)
    }

    fn ipc_has_monitor(&self, name: &str) -> bool {
        Api::monitors(self).iter().any(|m| m.name == name)
    }

    fn workspace_index(&self, name: &str) -> Option<usize> {
        self.workspaces.list.iter().position(|ws| ws.name == name)
    }

    fn ipc_run(&mut self, id: u64, action: Wire) -> Reply {
        // Keys do nothing to the session while it is locked, and neither may this.
        if self.lock.is_locked() {
            return Reply::err(id, ErrorCode::Failed, "the session is locked");
        }
        let action = match action {
            Wire::Close => Action::Close,
            Wire::ToggleMonocle => Action::ToggleMonocle,
            Wire::ToggleSplit => Action::ToggleSplit,
            Wire::Focus(d) => Action::Focus(direction(d)),
            Wire::Swap(d) => Action::Swap(direction(d)),
            Wire::Resize(d) => Action::Resize(direction(d)),
            Wire::Show(name) => match self.workspace_index(&name) {
                Some(index) => Action::Show(index),
                None => return not_found(id, "workspace", &name),
            },
            Wire::MoveTo(name) => match self.workspace_index(&name) {
                Some(index) => Action::MoveTo(index),
                None => return not_found(id, "workspace", &name),
            },
        };
        self.run(action);
        Reply::done(id)
    }

    fn ipc_monitors(&self) -> Vec<Monitor> {
        Api::monitors(self)
            .into_iter()
            .map(|m| {
                let workspace = self
                    .outputs
                    .iter()
                    .position(|o| o.name() == m.name)
                    .and_then(|i| self.workspaces.shown.get(i))
                    .map(|&w| self.workspaces.list[w].name.to_string());
                Monitor {
                    name: m.name,
                    enabled: m.enabled,
                    active: m.active,
                    rotation: m.rotation,
                    workspace,
                }
            })
            .collect()
    }

    fn ipc_workspaces(&self) -> Vec<Workspace> {
        self.workspaces
            .list
            .iter()
            .enumerate()
            .map(|(i, ws)| Workspace {
                name: ws.name.to_string(),
                mode: wire_mode(ws.mode),
                monitor: self
                    .workspaces
                    .monitor_of(i)
                    .and_then(|m| self.outputs.get(m))
                    .map(|o| o.name()),
                windows: ws.windows().count(),
            })
            .collect()
    }

    fn focused_app_id(&self) -> Option<String> {
        let window = self.focused_window()?;
        window.toplevel().and_then(crate::wm::app_id)
    }

    fn ipc_focused(&self) -> Option<Focused> {
        let window = self.focused_window()?;
        let current = self.workspaces.current();
        let shown = self.workspaces.monitor_of(current);
        let placed = shown.and_then(|monitor| {
            let placed = self
                .visible(monitor)
                .into_iter()
                .find(|p| p.window == window)?;
            let origin = self.output_rect(&self.outputs[monitor]).loc;
            let (loc, size) = (placed.rect.loc - origin, placed.rect.size);
            Some((self.outputs[monitor].name(), [loc.x, loc.y, size.w, size.h]))
        });
        Some(Focused {
            workspace: self.workspaces.list[current].name.to_string(),
            app_id: self.focused_app_id(),
            monitor: placed.as_ref().map(|(name, _)| name.clone()),
            area: placed.map(|(_, area)| area),
        })
    }

    /// Every shown window's rectangle, each monitor's from bottom to top.
    fn ipc_window_areas(&self) -> Vec<WindowArea> {
        let focused = self.focused_window();
        let mut areas = Vec::new();
        for (monitor, output) in self.outputs.iter().enumerate() {
            let origin = self.output_rect(output).loc;
            for placed in self.visible(monitor) {
                let (loc, size) = (placed.rect.loc - origin, placed.rect.size);
                areas.push(WindowArea {
                    monitor: output.name(),
                    area: [loc.x, loc.y, size.w, size.h],
                    focused: focused.as_ref() == Some(&placed.window),
                });
            }
        }
        areas
    }

    pub(super) fn ipc_snapshot(&self) -> Snapshot {
        Snapshot {
            monitors: self
                .outputs
                .iter()
                .zip(&self.workspaces.shown)
                .map(|(o, &w)| (o.name(), self.workspaces.list[w].name.to_string()))
                .collect(),
            layouts: self
                .workspaces
                .list
                .iter()
                .map(|ws| (ws.name.to_string(), wire_mode(ws.mode)))
                .collect(),
            focus: (
                self.workspaces.list[self.workspaces.current()]
                    .name
                    .to_string(),
                self.focused_app_id(),
            ),
            locked: self.lock.is_locked(),
        }
    }
}

fn not_found(id: u64, what: &str, name: &str) -> Reply {
    Reply::err(
        id,
        ErrorCode::NotFound,
        format!("no {what} \"{}\"", name.escape_debug()),
    )
}
