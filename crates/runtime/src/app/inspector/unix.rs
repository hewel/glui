use super::server::Cleanup;
pub(super) use std::os::unix::net::UnixStream as Stream;
use std::{
    fs::{self, File, OpenOptions, Permissions},
    io::{self, Read},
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
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        fd.events |= libc::POLLRDHUP;
    }
    unsafe { libc::poll(&mut fd, 1, 0) == 0 }
}
