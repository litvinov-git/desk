//! The wallpaper under everything (`~/.config/desk/compositor.toml`, the `wallpaper` crate). A thread of its own has
//! the pictures prepared by `compositor wallpaper` and reads them; the first frame that shows one makes a texture of it.

use std::{
    ffi::OsString,
    process::{Command, Stdio},
    sync::mpsc::{Sender, channel},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            ImportMem, Renderer,
            element::{Id, Kind, texture::TextureRenderElement},
            gles::{GlesRenderer, GlesTexture},
        },
    },
    reexports::calloop::{self, LoopHandle},
    utils::{Logical, Rectangle, Size, Transform},
};

use crate::state::State;

pub const WALLPAPER: wallpaper::App = wallpaper::App {
    name: "compositor",
    scaled: false,
    // The keys of `user.rs`.
    others: &[
        "gap",
        "smart_gaps",
        "smart_gaps_monocle",
        "corner_radius",
        "background",
        "resize_step",
        "border",
        "binds",
    ],
};

type Pixels = (u32, u32);

/// For monitors of one size: the picture's size and its pixels as `Xrgb8888`.
struct Read {
    monitor: Pixels,
    size: Pixels,
    pixels: Vec<u8>,
}

enum Picture {
    Read(Read),
    Shown(Pixels, Pixels, GlesTexture, Id),
}

impl Picture {
    fn monitor(&self) -> Pixels {
        match self {
            Picture::Read(read) => read.monitor,
            Picture::Shown(monitor, ..) => *monitor,
        }
    }
}

#[derive(Default)]
pub struct Paper {
    ask: Option<Sender<Vec<Pixels>>>,
    /// The monitors' sizes, shown workspaces and the hub's monitor when the thread was last asked.
    asked: (Vec<Pixels>, Vec<usize>, Option<usize>),
    pictures: Vec<Picture>,
}

impl Paper {
    /// Starts the thread. `socket` is where `compositor wallpaper` asks for the monitors.
    pub fn start(
        &mut self,
        handle: &LoopHandle<'static, State>,
        socket: OsString,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (ask, asked) = channel::<Vec<Pixels>>();
        let (tell, told) = calloop::channel::channel::<Vec<Read>>();
        handle.insert_source(told, |event, _, state| {
            if let calloop::channel::Event::Msg(read) = event {
                state.paper.pictures = read.into_iter().map(Picture::Read).collect();
                state.needs_redraw = true;
            }
        })?;
        std::thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let mut follow = Follow::default();
                while let Ok(mut monitors) = asked.recv() {
                    // Those that piled up while a picture was prepared are one.
                    while let Ok(later) = asked.try_recv() {
                        monitors = later;
                    }
                    if let Some(read) = follow.look(monitors, &socket)
                        && tell.send(read).is_err()
                    {
                        return;
                    }
                }
            })?;
        self.ask = Some(ask);
        Ok(())
    }

    /// Has the thread look again at the next `follow`, whatever the monitors show: the config may have changed.
    pub fn forget(&mut self) {
        self.asked = Default::default();
    }

    /// Has the thread look again if the monitors or what they show have changed.
    pub fn follow(&mut self, monitors: Vec<Pixels>, shown: &[usize], hub: Option<usize>) {
        let asked = (monitors.clone(), shown.to_vec(), hub);
        if monitors.is_empty() || self.asked == asked {
            return;
        }
        self.asked = asked;
        if let Some(ask) = &self.ask {
            let _ = ask.send(monitors);
        }
    }

    /// The picture over a monitor of this size; while there is none prepared for it, another one cut to fit.
    pub fn element(
        &mut self,
        renderer: &mut GlesRenderer,
        monitor: Size<i32, Logical>,
    ) -> Option<TextureRenderElement<GlesTexture>> {
        let wanted = (monitor.w as u32, monitor.h as u32);
        let exact = self.pictures.iter().position(|p| p.monitor() == wanted);
        let index = exact.or((!self.pictures.is_empty()).then_some(0))?;
        if let Picture::Read(read) = &self.pictures[index] {
            let size = (read.size.0 as i32, read.size.1 as i32).into();
            match renderer.import_memory(&read.pixels, Fourcc::Xrgb8888, size, false) {
                Ok(texture) => {
                    let monitor = read.monitor;
                    self.pictures[index] = Picture::Shown(monitor, read.size, texture, Id::new());
                }
                Err(err) => {
                    tracing::warn!(?err, "cannot show the wallpaper");
                    self.pictures.remove(index);
                    return None;
                }
            }
        }
        let Picture::Shown(_, size, texture, id) = &self.pictures[index] else {
            return None;
        };
        // The middle of it that has the monitor's shape.
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let scale = (f64::from(monitor.w) / w).max(f64::from(monitor.h) / h);
        let (cw, ch) = (f64::from(monitor.w) / scale, f64::from(monitor.h) / scale);
        let crop = Rectangle::new(((w - cw) / 2.0, (h - ch) / 2.0).into(), (cw, ch).into());
        Some(TextureRenderElement::from_static_texture(
            id.clone(),
            renderer.context_id(),
            (0.0, 0.0),
            texture.clone(),
            1,
            Transform::Normal,
            None,
            Some(crop),
            Some(monitor),
            Some(vec![Rectangle::from_size(
                (size.0 as i32, size.1 as i32).into(),
            )]),
            Kind::Unspecified,
        ))
    }
}

/// What the thread remembers.
#[derive(Default)]
struct Follow {
    /// What was last prepared for, so that a picture that cannot be read is not tried over and over.
    tried: Option<(wallpaper::Picture, Vec<Pixels>)>,
    /// What was last sent.
    sent: Option<(Option<std::time::SystemTime>, Vec<Pixels>)>,
    complaint: String,
}

impl Follow {
    /// The pictures for these monitors, if they are not what was last sent. A mistake in the config changes nothing.
    fn look(&mut self, monitors: Vec<Pixels>, socket: &OsString) -> Option<Vec<Read>> {
        let asked = match WALLPAPER.config() {
            Ok(asked) => asked,
            Err(err) => {
                self.complain(err);
                return None;
            }
        };
        let directory = WALLPAPER.directory()?;
        if let Some(asked) = &asked {
            let exact = |&m: &Pixels| wallpaper::read(&directory, m).is_some_and(|p| p.0 == m);
            let wanted = (asked.clone(), monitors.clone());
            if (wallpaper::stale(asked, &directory) || !monitors.iter().all(exact))
                && self.tried.as_ref() != Some(&wanted)
            {
                self.tried = Some(wanted);
                if let Err(err) = prepare(socket) {
                    self.complain(format!("cannot prepare the wallpaper: {err}"));
                }
            }
        }
        let version = asked.and_then(|_| wallpaper::prepared(&directory));
        let now = (version, monitors);
        if self.sent.as_ref() == Some(&now) {
            return None;
        }
        let read = |&monitor: &Pixels| {
            let (size, pixels) = wallpaper::read(&directory, monitor)?;
            Some(Read {
                monitor,
                size,
                pixels,
            })
        };
        let pictures = if now.0.is_some() {
            now.1.iter().filter_map(read).collect()
        } else {
            Vec::new()
        };
        self.sent = Some(now);
        Some(pictures)
    }

    fn complain(&mut self, trouble: String) {
        if self.complaint != trouble {
            tracing::warn!("{trouble}");
            self.complaint = trouble;
        }
    }
}

/// Runs `compositor wallpaper`: decoding a picture is for a process that does nothing else.
fn prepare(socket: &OsString) -> std::io::Result<()> {
    Command::new(std::env::current_exe()?)
        .arg("wallpaper")
        .env("WAYLAND_DISPLAY", socket)
        .stdin(Stdio::null())
        .status()
        .map(drop)
}
