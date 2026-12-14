//! Gives back the code of LLVM, which Mesa links against and the whole of which the kernel maps in as the hub starts to
//! draw (about 80 MB). The Intel driver never runs any of it, and the pages are only the file's: one that is needed
//! after all comes back from it.

use std::fs;

/// Where the code of the libraries named `named` is mapped, in the text of `/proc/self/maps`: what runs and is never
/// written.
fn code(maps: &str, named: &str) -> Vec<(usize, usize)> {
    maps.lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let (range, rights) = (fields.next()?, fields.next()?);
            let path = fields.nth(3)?;
            let file = path.rsplit('/').next()?;
            if rights != "r-xp" || !path.starts_with('/') || !file.starts_with(named) {
                return None;
            }
            let (from, to) = range.split_once('-')?;
            Some((usize::from_str_radix(from, 16).ok()?, usize::from_str_radix(to, 16).ok()?))
        })
        .collect()
}

/// Lets the pages of LLVM's code go. Call it once the drivers have started.
pub fn release_llvm() {
    let Ok(maps) = fs::read_to_string("/proc/self/maps") else { return };
    for (from, to) in code(&maps, "libLLVM") {
        // Safety: a private mapping of a file that is never written to reads the same from the file again, so dropping
        // its pages changes nothing for whoever runs or reads them.
        if unsafe { libc::madvise(from as *mut libc::c_void, to - from, libc::MADV_DONTNEED) } != 0 {
            eprintln!("hub: could not release LLVM's pages: {}", std::io::Error::last_os_error());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_code_of_the_library_is_chosen() {
        let maps = "1000-2000 r--p 00000000 103:02 7 /usr/lib/libLLVM.so.23.1\n\
                    2000-5000 r-xp 00001000 103:02 7 /usr/lib/libLLVM.so.23.1\n\
                    5000-6000 rw-p 00004000 103:02 7 /usr/lib/libLLVM.so.23.1\n\
                    7000-8000 r-xp 00000000 103:02 9 /usr/lib/libgallium-26.so\n\
                    9000-a000 r-xp 00000000 00:00 0\n";
        assert_eq!(code(maps, "libLLVM"), [(0x2000, 0x5000)]);
    }
}
