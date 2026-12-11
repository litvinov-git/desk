//! What a subscriber can be told changed. Rather than announcing changes from
//! every place that makes one, the compositor compares this picture with the
//! one before it after each batch of events.

use protocol::{Event, Mode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Monitor and the workspace it shows.
    pub monitors: Vec<(String, String)>,
    pub layouts: Vec<(String, Mode)>,
    /// The workspace of the focused monitor and the focused window's app id.
    pub focus: (String, Option<String>),
    pub locked: bool,
}

/// The events that take `old` to `new`, in a fixed order: workspaces, layouts,
/// focus, lock.
pub fn diff(old: &Snapshot, new: &Snapshot) -> Vec<Event> {
    let mut events = Vec::new();
    for (monitor, to) in &new.monitors {
        let before = old.monitors.iter().find(|(name, _)| name == monitor);
        // A monitor that just appeared is announced as added, not as a change.
        if let Some((_, from)) = before
            && from != to
        {
            events.push(Event::Workspace {
                monitor: monitor.clone(),
                from: from.clone(),
                to: to.clone(),
            });
        }
    }
    for (workspace, mode) in &new.layouts {
        let before = old.layouts.iter().find(|(name, _)| name == workspace);
        if before.is_some_and(|(_, was)| was != mode) {
            events.push(Event::Layout {
                workspace: workspace.clone(),
                mode: *mode,
            });
        }
    }
    if old.focus != new.focus {
        events.push(Event::Focus {
            workspace: new.focus.0.clone(),
            app_id: new.focus.1.clone(),
        });
    }
    if old.locked != new.locked {
        events.push(Event::Lock { locked: new.locked });
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Snapshot {
        Snapshot {
            monitors: vec![("eDP-1".into(), "A".into()), ("DP-1".into(), "S".into())],
            layouts: vec![("A".into(), Mode::Dwindle), ("S".into(), Mode::Dwindle)],
            focus: ("A".into(), Some("firefox".into())),
            locked: false,
        }
    }

    #[test]
    fn nothing_changed_nothing_said() {
        assert!(diff(&base(), &base()).is_empty());
    }

    #[test]
    fn a_monitor_showing_another_workspace() {
        let mut new = base();
        new.monitors[1].1 = "D".into();
        assert_eq!(
            diff(&base(), &new),
            [Event::Workspace {
                monitor: "DP-1".into(),
                from: "S".into(),
                to: "D".into()
            }]
        );
    }

    #[test]
    fn swapping_two_monitors_reports_both() {
        let mut new = base();
        new.monitors = vec![("eDP-1".into(), "S".into()), ("DP-1".into(), "A".into())];
        assert_eq!(diff(&base(), &new).len(), 2);
    }

    #[test]
    fn a_new_monitor_is_not_a_workspace_change() {
        let mut new = base();
        new.monitors.push(("HDMI-1".into(), "D".into()));
        assert!(diff(&base(), &new).is_empty());
        // Nor is one that went away.
        assert!(diff(&new, &base()).is_empty());
    }

    #[test]
    fn layout_focus_and_lock() {
        let mut new = base();
        new.layouts[0].1 = Mode::Monocle;
        new.focus = ("S".into(), None);
        new.locked = true;
        assert_eq!(
            diff(&base(), &new),
            [
                Event::Layout {
                    workspace: "A".into(),
                    mode: Mode::Monocle
                },
                Event::Focus {
                    workspace: "S".into(),
                    app_id: None
                },
                Event::Lock { locked: true },
            ]
        );
    }
}
