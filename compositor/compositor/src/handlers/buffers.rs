//! Client buffers: shared memory, GPU buffers and their synchronization. The
//! pre-commit blocker follows anvil.

use smithay::{
    backend::{allocator::dmabuf::Dmabuf, renderer::ImportDma},
    reexports::{
        calloop::Interest,
        wayland_server::{
            Resource,
            protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
        },
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{
            Blocker, BufferAssignment, CompositorHandler, SurfaceAttributes, add_blocker,
            add_pre_commit_hook, with_states,
        },
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier, get_dmabuf},
        drm_syncobj::{DrmSyncobjCachedState, DrmSyncobjHandler, DrmSyncobjState},
        shm::{ShmHandler, ShmState},
    },
};

use crate::state::State;

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.protocols.shm
    }
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.protocols.dmabuf
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: Dmabuf,
        notifier: ImportNotifier,
    ) {
        let imported = self
            .backend
            .as_mut()
            .is_some_and(|b| b.renderer().import_dmabuf(&dmabuf, None).is_ok());
        if imported {
            let _ = notifier.successful::<State>();
        } else {
            notifier.failed();
        }
    }
}

impl DrmSyncobjHandler for State {
    fn drm_syncobj_state(&mut self) -> Option<&mut DrmSyncobjState> {
        self.protocols.drm_syncobj.as_mut()
    }
}

/// Holds a commit back until the GPU has finished drawing its buffer, so that a
/// slow client never stalls or tears our frame.
pub fn block_until_ready(surface: &WlSurface) {
    add_pre_commit_hook::<State, _>(surface, |state, _, surface| {
        let (dmabuf, acquire) = with_states(surface, |states| {
            let dmabuf = match &states
                .cached_state
                .get::<SurfaceAttributes>()
                .pending()
                .buffer
            {
                Some(BufferAssignment::NewBuffer(buffer)) => get_dmabuf(buffer).cloned().ok(),
                _ => None,
            };
            let mut sync = states.cached_state.get::<DrmSyncobjCachedState>();
            (dmabuf, sync.pending().acquire_point.clone())
        });
        let Some(dmabuf) = dmabuf else {
            return;
        };
        // The explicit fence if the client gave one, else the buffer itself.
        if let Some(acquire) = acquire
            && let Ok((blocker, source)) = acquire.generate_blocker()
        {
            block(state, surface, blocker, source);
        } else if let Ok((blocker, source)) = dmabuf.generate_blocker(Interest::READ) {
            block(state, surface, blocker, source);
        }
    });
}

/// Blocks a surface until `source` fires.
fn block<S>(
    state: &mut State,
    surface: &WlSurface,
    blocker: impl Blocker + Send + 'static,
    source: S,
) where
    S: smithay::reexports::calloop::EventSource<Ret = Result<(), std::io::Error>> + 'static,
    S::Metadata: 'static,
{
    let Some(client) = surface.client() else {
        return;
    };
    let inserted = state.loop_handle.insert_source(source, move |_, _, state| {
        let dh = state.display_handle.clone();
        state
            .client_compositor_state(&client)
            .blocker_cleared(state, &dh);
        Ok(())
    });
    if inserted.is_ok() {
        add_blocker(surface, blocker);
    }
}
