//! The notification daemon's logic, with no toolkit, no D-Bus and no Wayland: the model, the queue with its timers
//! as pure state, the rules and the config, the markup subset, and the control socket's wire types and client.
//! `desk-notify` drives it; `notifctl` and the hub's center speak [`wire`].

pub mod center;
pub mod client;
pub mod config;
pub mod markup;
pub mod model;
pub mod wire;

pub use center::{Center, CenterError, Effect, Shown, Signal, Timeout, Visible};
pub use config::{Config, ConfigError};
pub use model::{Action, CloseReason, Hints, Image, Millis, Notice, Notification, Now, RawImage, Urgency};
