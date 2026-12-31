//! What macOS counts for this process (`proc_pidinfo`). No crate here has the
//! call without `unsafe` code, so this module makes it. It and `files/ofd.rs`
//! are the two places in the workspace with `unsafe` code.

use nix::libc;

/// The resident memory in octets, or none when the system does not say.
pub(super) fn resident() -> Option<u64> {
    let mut info = libc::proc_taskinfo {
        pti_virtual_size: 0,
        pti_resident_size: 0,
        pti_total_user: 0,
        pti_total_system: 0,
        pti_threads_user: 0,
        pti_threads_system: 0,
        pti_policy: 0,
        pti_faults: 0,
        pti_pageins: 0,
        pti_cow_faults: 0,
        pti_messages_sent: 0,
        pti_messages_received: 0,
        pti_syscalls_mach: 0,
        pti_syscalls_unix: 0,
        pti_csw: 0,
        pti_threadnum: 0,
        pti_numrunning: 0,
        pti_priority: 0,
    };
    let pid = i32::try_from(std::process::id()).ok()?;
    let size = i32::try_from(size_of_val(&info)).ok()?;
    let into = (&raw mut info).cast();
    // SAFETY: `into` points at `info`, which nothing else uses during the call
    // and which is `size` octets, the most that the kernel writes. The struct
    // is integers alone, so any octets are a value of it. The kernel keeps no
    // pointer to it after the call.
    let written = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKINFO, 0, into, size) };
    (written == size).then_some(info.pti_resident_size)
}
