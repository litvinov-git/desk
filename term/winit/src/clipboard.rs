//! The Wayland clipboard and primary selection, which winit does not reach.

use winit::raw_window_handle::RawDisplayHandle;

pub struct Clipboard(smithay_clipboard::Clipboard);

impl Clipboard {
    /// `None` on a display that is not Wayland's.
    ///
    /// # Safety
    /// The display must outlive the value.
    pub unsafe fn new(display: RawDisplayHandle) -> Option<Self> {
        let RawDisplayHandle::Wayland(handle) = display else { return None };
        // SAFETY: the caller's promise.
        Some(Self(unsafe { smithay_clipboard::Clipboard::new(handle.display.as_ptr()) }))
    }

    pub fn store(&self, primary: bool, text: String) {
        if primary { self.0.store_primary(text) } else { self.0.store(text) }
    }

    /// The text there, if there is any. Waits for the program that has it.
    pub fn load(&self, primary: bool) -> Option<String> {
        let loaded = if primary { self.0.load_primary() } else { self.0.load() };
        loaded.ok().filter(|text| !text.is_empty())
    }
}
