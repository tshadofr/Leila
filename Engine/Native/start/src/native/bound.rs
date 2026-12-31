//! Has a process end with this one: the launcher ends this one alone. From Tequila 0.7.1 (GPL-3.0-or-later).

use std::process::Child;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};

struct Handle(HANDLE);

impl Handle {
    fn of(handle: HANDLE) -> std::io::Result<Handle> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE { Err(std::io::Error::last_os_error()) } else { Ok(Handle(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: ours, once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Has a process and all it starts end when this one does, whichever way that happens: the launcher ends this one alone.
pub(super) struct Bound(Handle);

impl Bound {
    pub(super) fn new(child: &Child) -> std::io::Result<Bound> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: a job of our own that no other process has a handle of, told one thing by the structure for it, and the child's own handle.
        unsafe {
            let job = Handle::of(CreateJobObjectW(std::ptr::null(), std::ptr::null()))?;
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let told = SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32);
            if told == 0 || AssignProcessToJobObject(job.0, child.as_raw_handle()) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Bound(job))
        }
    }

    /// Ends all of them now.
    pub(super) fn end(&self) {
        // SAFETY: our own job.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0.0, 1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_bound_ends_with_us() {
        let mut other = std::process::Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let began = std::time::Instant::now();
        drop(Bound::new(&other).unwrap());
        other.wait().unwrap();
        assert!(began.elapsed().as_secs() < 30);
    }
}
