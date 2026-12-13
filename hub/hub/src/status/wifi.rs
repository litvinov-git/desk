//! The wireless interface, asked over nl80211 (generic netlink), as `iw dev ... link` does: no privileges and no network
//! daemon in particular needed.

use std::{
    fs,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

use deskkit::system::Wifi;

const GENL_ID_CTRL: u16 = 16;
const CTRL_CMD_GETFAMILY: u8 = 3;
const CTRL_ATTR_FAMILY_ID: u16 = 1;
const CTRL_ATTR_FAMILY_NAME: u16 = 2;
const GET_INTERFACE: u8 = 5;
const GET_STATION: u8 = 17;
const ATTR_IFINDEX: u16 = 3;
const ATTR_STA_INFO: u16 = 21;
const ATTR_WIPHY_FREQ: u16 = 38;
const ATTR_SSID: u16 = 52;
const STA_INFO_SIGNAL: u16 = 7;

/// The first wireless interface and what it is connected to; `None` without one.
pub fn read() -> Option<Wifi> {
    let interface = fs::read_dir("/sys/class/net")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("wireless").exists() || p.join("phy80211").exists())?;
    let mut wifi = Wifi { on: !super::blocked("wlan"), ..Default::default() };
    let index = fs::read_to_string(interface.join("ifindex")).ok().and_then(|t| t.trim().parse::<u32>().ok());
    if let Some(index) = index.filter(|_| wifi.on) {
        link(&mut wifi, index);
    }
    Some(wifi)
}

/// Fills in the network, its frequency and the signal.
fn link(wifi: &mut Wifi, index: u32) -> Option<()> {
    let socket = Socket::open()?;
    let name = attribute(CTRL_ATTR_FAMILY_NAME, b"nl80211\0");
    let family = socket.ask(GENL_ID_CTRL, CTRL_CMD_GETFAMILY, &name, false)?;
    let family = attributes(family.first()?).find(|a| a.0 == CTRL_ATTR_FAMILY_ID)?.1;
    let family = u16::from_ne_bytes(family.get(..2)?.try_into().ok()?);
    let index = attribute(ATTR_IFINDEX, &index.to_ne_bytes());

    for (kind, value) in attributes(socket.ask(family, GET_INTERFACE, &index, false)?.first()?) {
        match kind {
            ATTR_SSID => wifi.network = Some(String::from_utf8_lossy(value).into_owned()),
            ATTR_WIPHY_FREQ => wifi.frequency = value.get(..4)?.try_into().ok().map(u32::from_ne_bytes),
            _ => {}
        }
    }
    // A station is the access point this one is connected to.
    wifi.network.as_ref()?;
    for reply in socket.ask(family, GET_STATION, &index, true)? {
        let info = attributes(&reply).find(|a| a.0 == ATTR_STA_INFO)?.1;
        wifi.signal = attributes(info).find(|a| a.0 == STA_INFO_SIGNAL).and_then(|a| a.1.first()).map(|&s| s as i8);
    }
    Some(())
}

/// One netlink attribute, padded.
fn attribute(kind: u16, value: &[u8]) -> Vec<u8> {
    let length = 4 + value.len();
    let mut out = Vec::with_capacity(length.next_multiple_of(4));
    out.extend((length as u16).to_ne_bytes());
    out.extend(kind.to_ne_bytes());
    out.extend(value);
    out.resize(length.next_multiple_of(4), 0);
    out
}

/// The attributes in `data`, as (kind, value).
fn attributes(mut data: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let length = u16::from_ne_bytes(data.get(..2)?.try_into().ok()?) as usize;
        let kind = u16::from_ne_bytes(data.get(2..4)?.try_into().ok()?);
        let value = data.get(4..length)?;
        data = data.get(length.next_multiple_of(4)..).unwrap_or_default();
        // The top two bits are flags.
        Some((kind & 0x3fff, value))
    })
}

struct Socket(OwnedFd);

impl Socket {
    fn open() -> Option<Self> {
        // Safety: plain system calls; the descriptor is checked and then owned.
        unsafe {
            let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_GENERIC);
            if fd < 0 {
                return None;
            }
            let socket = Self(OwnedFd::from_raw_fd(fd));
            // A reply that does not come must not stop the other readings.
            let timeout = libc::timeval { tv_sec: 1, tv_usec: 0 };
            let size = std::mem::size_of_val(&timeout) as libc::socklen_t;
            libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, (&raw const timeout).cast(), size);
            Some(socket)
        }
    }

    /// Sends a request and returns the attributes of each reply; `dump` asks for all there are. `None` on an error.
    fn ask(&self, family: u16, command: u8, attributes: &[u8], dump: bool) -> Option<Vec<Vec<u8>>> {
        let flags = (libc::NLM_F_REQUEST | if dump { libc::NLM_F_DUMP } else { 0 }) as u16;
        let mut request = Vec::new();
        // nlmsghdr (length, type, flags, sequence, port), then genlmsghdr (command, version, reserved).
        request.extend((20 + attributes.len() as u32).to_ne_bytes());
        request.extend(family.to_ne_bytes());
        request.extend(flags.to_ne_bytes());
        request.extend([0; 8]);
        request.extend([command, 1, 0, 0]);
        request.extend(attributes);
        // Safety: the buffer is valid for its length; the kernel is the default destination.
        let sent = unsafe { libc::send(self.0.as_raw_fd(), request.as_ptr().cast(), request.len(), 0) };
        if sent != request.len() as isize {
            return None;
        }
        let mut replies = Vec::new();
        let mut buffer = vec![0u8; 32 * 1024];
        loop {
            // Safety: the buffer is valid for its length.
            let got = unsafe { libc::recv(self.0.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len(), 0) };
            let mut data = buffer.get(..usize::try_from(got).ok()?)?;
            while data.len() >= 16 {
                let length = u32::from_ne_bytes(data[..4].try_into().ok()?) as usize;
                match i32::from(u16::from_ne_bytes(data[4..6].try_into().ok()?)) {
                    libc::NLMSG_DONE => return Some(replies),
                    libc::NLMSG_ERROR => return None,
                    _ => replies.push(data.get(20..length)?.to_vec()),
                }
                data = data.get(length.next_multiple_of(4)..).unwrap_or_default();
            }
            if !dump {
                return Some(replies);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_read_back() {
        let both = [attribute(ATTR_SSID, b"home!"), attribute(ATTR_IFINDEX, &3u32.to_ne_bytes())].concat();
        let read: Vec<_> = attributes(&both).collect();
        assert_eq!(read, [(ATTR_SSID, &b"home!"[..]), (ATTR_IFINDEX, &3u32.to_ne_bytes()[..])]);
    }
}
