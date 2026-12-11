//! What is waiting to be sent to one client. Bounded, so that a client that
//! stops reading cannot make the compositor hold on to its messages forever.

use std::{
    collections::VecDeque,
    io::{self, Write},
};

#[derive(Debug, PartialEq, Eq)]
pub struct Overflow;

pub struct Outbox {
    queue: VecDeque<u8>,
    limit: usize,
}

impl Outbox {
    pub fn new(limit: usize) -> Self {
        Self {
            queue: VecDeque::new(),
            limit,
        }
    }

    /// Queues bytes, or refuses them (and queues nothing) if more than `limit`
    /// would be waiting.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), Overflow> {
        if self.queue.len() + bytes.len() > self.limit {
            return Err(Overflow);
        }
        self.queue.extend(bytes);
        Ok(())
    }

    /// Writes what the receiver takes now. Stopping because it would block is
    /// not an error: the rest goes out on a later call.
    pub fn flush(&mut self, to: &mut impl Write) -> io::Result<()> {
        loop {
            let (front, _) = self.queue.as_slices();
            if front.is_empty() {
                return Ok(());
            }
            match to.write(front) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => drop(self.queue.drain(..n)),
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes `room` bytes, then would block.
    struct Slow {
        taken: Vec<u8>,
        room: usize,
    }

    impl Write for Slow {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let n = bytes.len().min(self.room).min(3);
            self.taken.extend(&bytes[..n]);
            self.room -= n;
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn what_is_not_taken_stays_and_goes_out_later_in_order() {
        let mut outbox = Outbox::new(100);
        outbox.push(b"hello ").unwrap();
        outbox.push(b"world\n").unwrap();
        let mut slow = Slow {
            taken: vec![],
            room: 5,
        };
        outbox.flush(&mut slow).unwrap();
        assert_eq!(slow.taken, b"hello");
        slow.room = 100;
        outbox.flush(&mut slow).unwrap();
        assert_eq!(slow.taken, b"hello world\n");
        // Nothing left to send.
        outbox.flush(&mut slow).unwrap();
        assert_eq!(slow.taken, b"hello world\n");
    }

    #[test]
    fn a_reader_that_stalls_hits_the_limit_and_nothing_is_half_queued() {
        let mut outbox = Outbox::new(10);
        outbox.push(b"123456").unwrap();
        assert_eq!(outbox.push(b"78901"), Err(Overflow));
        // The refused message left nothing behind.
        outbox.push(b"7890").unwrap();
        let mut slow = Slow {
            taken: vec![],
            room: 100,
        };
        outbox.flush(&mut slow).unwrap();
        assert_eq!(slow.taken, b"1234567890");
    }

    #[test]
    fn room_comes_back_once_the_reader_catches_up() {
        let mut outbox = Outbox::new(4);
        outbox.push(b"abcd").unwrap();
        assert_eq!(outbox.push(b"e"), Err(Overflow));
        let mut slow = Slow {
            taken: vec![],
            room: 100,
        };
        outbox.flush(&mut slow).unwrap();
        outbox.push(b"efgh").unwrap();
    }

    #[test]
    fn a_broken_connection_is_an_error() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut outbox = Outbox::new(10);
        outbox.push(b"x").unwrap();
        assert!(outbox.flush(&mut Closed).is_err());
    }
}
