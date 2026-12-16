use super::{
    MAX_CLIENTS,
    server::{Cleanup, Interest},
};
use crate::time::Instant;
pub(super) use std::os::unix::net::UnixStream as Stream;
use std::{
    fs::{self, File, OpenOptions, Permissions},
    io::{self, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{OpenOptionsExt, PermissionsExt},
            net::UnixListener,
        },
    },
    path::{Path, PathBuf},
};

pub(super) fn random(buf: &mut [u8; 32]) -> io::Result<()> {
    File::open("/dev/urandom")?.read_exact(buf)
}

pub(super) fn private_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if let Err(e) = file.set_permissions(Permissions::from_mode(0o600)) {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(file)
}

pub(super) struct Listener {
    socket: UnixListener,
    _cleanup: Cleanup,
}
impl Listener {
    pub(super) fn bind(path: PathBuf) -> io::Result<Self> {
        // Never unlink an existing endpoint (including another live server).
        let socket = UnixListener::bind(&path)?;
        let cleanup = Cleanup(path);
        fs::set_permissions(&cleanup.0, Permissions::from_mode(0o600))?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            _cleanup: cleanup,
        })
    }

    pub(super) fn accept(&mut self) -> io::Result<Option<Stream>> {
        let (stream, _) = self.socket.accept()?;
        if !same_user(stream.as_raw_fd()) {
            return Ok(None);
        }
        stream.set_nonblocking(true)?;
        Ok(Some(stream))
    }
}

fn same_user(fd: libc::c_int) -> bool {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    unsafe {
        let mut cred = std::mem::MaybeUninit::<libc::ucred>::uninit();
        let mut size = size_of::<libc::ucred>() as libc::socklen_t;
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            cred.as_mut_ptr().cast(),
            &mut size,
        ) == 0
            && size as usize == size_of::<libc::ucred>()
            && cred.assume_init().uid == libc::geteuid()
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    unsafe {
        let (mut uid, mut gid) = (0, 0);
        libc::getpeereid(fd, &mut uid, &mut gid) == 0 && uid == libc::geteuid()
    }
}

pub(super) fn connected(stream: &Stream) -> bool {
    let mut fd = libc::pollfd {
        fd: stream.as_raw_fd(),
        events: 0,
        revents: 0,
    };
    // A peer that shut down only its writer can still receive the reply.
    unsafe { libc::poll(&mut fd, 1, 0) };
    fd.revents & (libc::POLLHUP | libc::POLLERR) == 0
}

#[derive(Clone)]
pub(super) struct Waker(std::sync::Arc<io::PipeWriter>);
pub(super) struct Waiter(io::PipeReader);

pub(super) fn waker() -> io::Result<(Waker, Waiter)> {
    // std creates close-on-exec descriptors; neither end may block the UI.
    let (reader, writer) = io::pipe()?;
    for fd in [reader.as_raw_fd(), writer.as_raw_fd()] {
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags == -1 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((Waker(writer.into()), Waiter(reader)))
}

impl Waker {
    pub(super) fn wake(&self) {
        // A full pipe already guarantees a wakeup.
        let _ = self.0.as_ref().write_all(&[1]);
    }
}

impl Waiter {
    pub(super) fn wait<'a>(
        &mut self,
        listener: &Listener,
        streams: impl Iterator<Item = (&'a Stream, Interest)>,
        deadline: Option<Instant>,
    ) -> io::Result<()> {
        let watch = |fd, events| libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        let mut fds = [watch(-1, 0); MAX_CLIENTS + 2];
        fds[0] = watch(self.0.as_raw_fd(), libc::POLLIN);
        fds[1] = watch(listener.socket.as_raw_fd(), libc::POLLIN);
        let mut count = 2;
        for (stream, interest) in streams {
            let events = match interest {
                Interest::Read => libc::POLLIN,
                Interest::Write => libc::POLLOUT,
                // poll always reports HUP and ERR, even without read interest.
                Interest::Pending => 0,
            };
            fds[count] = watch(stream.as_raw_fd(), events);
            count += 1;
        }
        let timeout = deadline.map_or(-1, |at| {
            at.saturating_duration_since(Instant::now())
                .as_nanos()
                .div_ceil(1_000_000)
                .min(i32::MAX as u128) as i32
        });
        if unsafe { libc::poll(fds.as_mut_ptr(), count as _, timeout) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        if fds[0].revents & libc::POLLIN != 0 {
            while self.0.read(&mut [0; 256]).is_ok_and(|n| n > 0) {}
        }
        Ok(())
    }
}
