//! The Windows account is the trust boundary. Verify the owner on the actual
//! connected handle before sending commands, even when the name is occupied.
use anyhow::{Result, ensure};
use std::{io, mem::size_of, os::windows::io::AsRawHandle, ptr::null_mut};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, LocalFree},
    Security::{Authorization::*, *},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

struct Allocation(*mut std::ffi::c_void);
impl Drop for Allocation {
    fn drop(&mut self) {
        // SAFETY: allocated by Convert* or GetSecurityInfo, owned exactly once.
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

// SAFETY: sid must point to a valid SID for this call.
unsafe fn sid_text(sid: PSID) -> Result<String> {
    let mut value = null_mut();
    // SAFETY: output is a newly allocated, NUL-terminated SID string.
    unsafe {
        check(ConvertSidToStringSidW(sid, &mut value))?;
        let _owner = Allocation(value.cast());
        let mut len = 0;
        while *value.add(len) != 0 {
            len += 1;
        }
        Ok(String::from_utf16(std::slice::from_raw_parts(value, len))?)
    }
}

pub fn current_sid() -> Result<String> {
    let mut token: HANDLE = null_mut();
    let mut needed = 0;
    // SAFETY: aligned, fixed-size storage for TOKEN_USER and a maximum Windows
    // SID. GetTokenInformation refuses a short buffer. The SID is read in place.
    unsafe {
        check(OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY,
            &mut token,
        ))?;
        let mut storage = [0usize; 64];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            storage.as_mut_ptr().cast(),
            size_of_val(&storage) as u32,
            &mut needed,
        );
        let result = check(ok);
        CloseHandle(token);
        result?;
        let user = &*storage.as_ptr().cast::<TOKEN_USER>();
        sid_text(user.User.Sid)
    }
}

pub fn listen(name: &str, sid: &str, first: bool) -> Result<NamedPipeServer> {
    let sddl: Vec<_> = format!("O:{sid}D:P(A;;GA;;;{sid})")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut sd = null_mut();
    // SAFETY: both SDDL and the converted descriptor outlive the synchronous
    // CreateNamedPipe call. Neither is retained by Tokio.
    unsafe {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        ))?;
        let _owner = Allocation(sd);
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        Ok(ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&raw mut attributes).cast())?)
    }
}

pub fn verify_owner(pipe: &impl AsRawHandle, sid: &str) -> Result<()> {
    let mut owner = null_mut();
    let mut sd = null_mut();
    // SAFETY: pipe stays open. owner points into the returned descriptor until
    // the local allocation is released.
    unsafe {
        let status = GetSecurityInfo(
            pipe.as_raw_handle(),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sd,
        );
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32).into());
        }
        let _owner = Allocation(sd);
        ensure!(
            !owner.is_null() && sid_text(owner)? == sid,
            "unexpected local host owner"
        );
    }
    Ok(())
}
