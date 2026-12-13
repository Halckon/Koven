//! Drain whichever child pipes are ready without blocking the supervisor.

use std::{
    io::{self, Read},
    os::fd::AsRawFd,
    process::{Child, ChildStderr, ChildStdout},
    time::Duration,
};

pub(super) struct Pipe<R> {
    reader: Option<R>,
    pub(super) bytes: Vec<u8>,
    pub(super) truncated: bool,
}

impl<R: Read + AsRawFd> Pipe<R> {
    fn new(reader: R) -> Self {
        Self {
            reader: Some(reader),
            bytes: Vec::new(),
            truncated: false,
        }
    }

    pub(super) fn closed(&self) -> bool {
        self.reader.is_none()
    }

    fn pollfd(&self) -> libc::pollfd {
        libc::pollfd {
            fd: self.reader.as_ref().map_or(-1, AsRawFd::as_raw_fd),
            events: libc::POLLIN,
            revents: 0,
        }
    }

    // Exactly one read per ready descriptor gives the other stream a turn and
    // returns control to the deadline check even for continuous writers.
    fn read_ready(&mut self) -> io::Result<()> {
        let Some(reader) = self.reader.as_mut() else {
            return Ok(());
        };
        let mut chunk = [0; 16 * 1024];
        match reader.read(&mut chunk) {
            Ok(0) => self.reader = None,
            Ok(count) => {
                let keep = count.min(65_536 - self.bytes.len());
                self.bytes.extend_from_slice(&chunk[..keep]);
                self.truncated |= keep < count;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        Ok(())
    }
}

pub(super) struct Pipes {
    pub(super) stdout: Pipe<ChildStdout>,
    pub(super) stderr: Pipe<ChildStderr>,
}

impl Pipes {
    pub(super) fn take(child: &mut Child) -> io::Result<Self> {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("run stdout pipe missing"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("run stderr pipe missing"))?;
        Ok(Self {
            stdout: Pipe::new(stdout),
            stderr: Pipe::new(stderr),
        })
    }

    pub(super) fn poll(&mut self, wait: Duration) -> io::Result<bool> {
        let mut fds = [self.stdout.pollfd(), self.stderr.pollfd()];
        // SAFETY: both entries are valid for the full call. Each nonnegative
        // descriptor is owned by its pipe, with this thread as its only reader.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, wait.as_millis() as libc::c_int) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::Interrupted {
                Ok(true)
            } else {
                Err(error)
            };
        }
        if fds[0].revents != 0 {
            self.stdout.read_ready()?;
        }
        if fds[1].revents != 0 {
            self.stderr.read_ready()?;
        }
        Ok(ready != 0)
    }

    pub(super) fn drain_after_timeout(&mut self) -> io::Result<()> {
        loop {
            if self.stdout.truncated {
                self.stdout.reader = None;
            }
            if self.stderr.truncated {
                self.stderr.reader = None;
            }
            if !self.poll(Duration::ZERO)? {
                return Ok(());
            }
        }
    }
}
