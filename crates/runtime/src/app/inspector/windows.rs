//! Nonblocking, local-only byte pipes. Both kernel objects use a protected
//! owner-rights DACL at creation, never a post-creation ACL change.
use super::server::Interest;
use crate::time::{Duration, Instant};
use std::sync::mpsc;
use std::{
    ffi::c_void,
    fs::File,
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, RawHandle},
    },
    path::{Path, PathBuf},
    ptr::null_mut,
};

#[derive(Clone)]
pub(super) struct Waker(mpsc::SyncSender<()>);
pub(super) struct Waiter(mpsc::Receiver<()>);

pub(super) fn waker() -> io::Result<(Waker, Waiter)> {
    let (tx, rx) = mpsc::sync_channel(1);
    Ok((Waker(tx), Waiter(rx)))
}

impl Waker {
    pub(super) fn wake(&self) {
        let _ = self.0.try_send(());
    }
}

impl Waiter {
    pub(super) fn wait<'a>(
        &mut self,
        _listener: &Listener,
        _streams: impl Iterator<Item = (&'a Stream, Interest)>,
        _deadline: Option<Instant>,
    ) -> io::Result<()> {
        // PIPE_NOWAIT requires periodic probes for new connections and bytes.
        let _ = self.0.recv_timeout(Duration::from_millis(4));
        Ok(())
    }
}

#[repr(C)]
struct Security {
    size: u32,
    descriptor: *mut c_void,
    inherit: i32,
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        s: *const u16,
        revision: u32,
        out: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(p: *mut c_void) -> *mut c_void;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *const Security,
        creation: u32,
        flags: u32,
        template: RawHandle,
    ) -> RawHandle;
    fn CreateNamedPipeW(
        name: *const u16,
        open: u32,
        mode: u32,
        instances: u32,
        out: u32,
        input: u32,
        timeout: u32,
        security: *const Security,
    ) -> RawHandle;
    fn ConnectNamedPipe(pipe: RawHandle, overlapped: *mut c_void) -> i32;
    fn PeekNamedPipe(
        pipe: RawHandle,
        buf: *mut c_void,
        size: u32,
        read: *mut u32,
        available: *mut u32,
        left: *mut u32,
    ) -> i32;
}
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: RawHandle, buf: *mut u8, len: u32, flags: u32) -> i32;
}

pub(super) fn random(buf: &mut [u8; 32]) -> io::Result<()> {
    // BCRYPT_USE_SYSTEM_PREFERRED_RNG
    if unsafe { BCryptGenRandom(null_mut(), buf.as_mut_ptr(), 32, 2) } != 0 {
        return Err(io::Error::other("BCryptGenRandom failed"));
    }
    Ok(())
}

fn create(open: impl FnOnce(&Security) -> RawHandle) -> io::Result<File> {
    let sddl: Vec<_> = "D:P(A;;GA;;;OW)\0".encode_utf16().collect();
    let mut security = Security {
        size: size_of::<Security>() as u32,
        descriptor: null_mut(),
        inherit: 0,
    };
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut security.descriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let handle = open(&security);
        let result = if handle as isize == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(File::from_raw_handle(handle))
        };
        LocalFree(security.descriptor);
        result
    }
}

pub(super) fn private_file(path: &Path) -> io::Result<File> {
    let mut name: Vec<_> = path.as_os_str().encode_wide().collect();
    if name.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    name.push(0);
    // GENERIC_WRITE, CREATE_NEW, FILE_FLAG_OPEN_REPARSE_POINT
    create(|security| unsafe {
        CreateFileW(
            name.as_ptr(),
            0x40000000,
            0,
            security,
            1,
            0x00200000,
            null_mut(),
        )
    })
}

pub(super) struct Listener {
    name: Vec<u16>,
    pending: File,
}
impl Listener {
    pub(super) fn bind(path: PathBuf) -> io::Result<Self> {
        let raw = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        let short = raw.strip_prefix(r"\\.\pipe\").unwrap_or(raw);
        if short.is_empty() || short.contains(['\\', '/', '\0']) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name: Vec<u16> = format!("\\\\.\\pipe\\{short}\0").encode_utf16().collect();
        let pending = Self::pipe(&name, 0x80000)?; // FILE_FLAG_FIRST_PIPE_INSTANCE
        Ok(Self { name, pending })
    }
    fn pipe(name: &[u16], flags: u32) -> io::Result<File> {
        // PIPE_ACCESS_DUPLEX, PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS
        create(|security| unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                3 | flags,
                1 | 8,
                6,
                65536,
                16384,
                0,
                security,
            )
        })
    }
    pub(super) fn accept(&mut self) -> io::Result<Option<Stream>> {
        if unsafe { ConnectNamedPipe(self.pending.as_raw_handle(), null_mut()) } == 0 {
            let error = io::Error::last_os_error();
            match error.raw_os_error() {
                Some(535) => (),              // ERROR_PIPE_CONNECTED
                Some(536) => return Ok(None), // ERROR_PIPE_LISTENING
                Some(232) => {
                    self.pending = Self::pipe(&self.name, 0)?;
                    return Ok(None);
                }
                _ => return Err(error),
            }
        }
        let next = Self::pipe(&self.name, 0)?;
        Ok(Some(Stream(std::mem::replace(&mut self.pending, next))))
    }
}

pub(super) struct Stream(File);
pub(super) fn connected(stream: &Stream) -> bool {
    unsafe {
        PeekNamedPipe(
            stream.0.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
        ) != 0
    }
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf) {
            Err(e) if e.raw_os_error() == Some(232) && connected(self) => {
                Err(io::ErrorKind::WouldBlock.into())
            }
            result => result,
        }
    }
}
impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.0.write(buf) {
            Ok(0) => Err(io::ErrorKind::WouldBlock.into()),
            result => result,
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
