//! Which file holds a font, asked of fontconfig in this process.

use std::{
    ffi::{CStr, CString, OsStr},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

use fontconfig_sys as fc;
use fontconfig_sys::constants::{FC_FILE, FC_INDEX};

/// A pattern of fontconfig's, destroyed with it.
struct Pattern(*mut fc::FcPattern);

impl Drop for Pattern {
    fn drop(&mut self) {
        // SAFETY: the pattern is ours, and nothing borrowed from it outlives it.
        unsafe { fc::FcPatternDestroy(self.0) }
    }
}

/// The file and the face in it that best match a fontconfig pattern, as `fc-match` finds them.
pub(crate) fn best(pattern: &str) -> Option<(PathBuf, usize)> {
    let pattern = CString::new(pattern).ok()?;
    // SAFETY: the string is terminated, and every pointer is checked before use. A null configuration
    // is the current one, which fontconfig loads on first use.
    unsafe {
        let query = fc::FcNameParse(pattern.as_ptr().cast());
        if query.is_null() {
            return None;
        }
        let query = Pattern(query);
        fc::FcConfigSubstitute(std::ptr::null_mut(), query.0, fc::FcMatchPattern);
        fc::FcDefaultSubstitute(query.0);
        let mut result = fc::FcResultNoMatch;
        let found = fc::FcFontMatch(std::ptr::null_mut(), query.0, &mut result);
        if found.is_null() {
            return None;
        }
        let found = Pattern(found);
        let (mut file, mut index) = (std::ptr::null_mut(), 0);
        if fc::FcPatternGetString(found.0, FC_FILE.as_ptr(), 0, &mut file) != fc::FcResultMatch {
            return None;
        }
        if fc::FcPatternGetInteger(found.0, FC_INDEX.as_ptr(), 0, &mut index) != fc::FcResultMatch {
            index = 0;
        }
        let file = CStr::from_ptr(file.cast());
        Some((PathBuf::from(OsStr::from_bytes(file.to_bytes())), usize::try_from(index).ok()?))
    }
}
