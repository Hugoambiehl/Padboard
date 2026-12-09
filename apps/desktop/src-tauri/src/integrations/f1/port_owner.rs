//! Another program on the telemetry's UDP port. Windows lets a socket
//! bind `127.0.0.1:20777` beside another program's `0.0.0.0:20777`
//! without an error (Windows test plan 41.2, Project Aeternum), and gives
//! the more specific one the game's packets: Padboard would take them
//! from that program without a word. `SO_EXCLUSIVEADDRUSE` does not
//! prevent it (Microsoft's table: a specific address beside a wildcard
//! one of the same user succeeds), and binding `0.0.0.0` to find out
//! could raise a firewall question: the system's UDP table is read
//! instead (`GetExtendedUdpTable`, no administrator rights). Linux
//! refuses such a bind itself.

/// Another process's UDP socket on `port`, on any local address: its
/// program's file name (or its process id).
#[must_use]
pub fn other_program(port: u16) -> Option<String> {
    #[cfg(windows)]
    {
        windows_impl::other_program(port)
    }
    #[cfg(not(windows))]
    {
        let _ = port;
        None
    }
}

#[cfg(windows)]
mod windows_impl {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedUdpTable, MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, UDP_TABLE_OWNER_PID,
    };

    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;

    pub fn other_program(port: u16) -> Option<String> {
        let me = std::process::id();
        // Ports are in network byte order, in the low 16 bits.
        let port_of = |p: u32| u16::from_be((p & 0xffff) as u16);
        let v4 = table::<MIB_UDPROW_OWNER_PID>(AF_INET)
            .unwrap_or_default()
            .into_iter()
            .map(|r| (port_of(r.dwLocalPort), r.dwOwningPid));
        let v6 = table::<MIB_UDP6ROW_OWNER_PID>(AF_INET6)
            .unwrap_or_default()
            .into_iter()
            .map(|r| (port_of(r.dwLocalPort), r.dwOwningPid));
        let pid = v4
            .chain(v6)
            .find(|&(p, pid)| p == port && pid != me)
            .map(|(_, pid)| pid)?;
        Some(
            crate::platform_tools::server_owner::process_path(pid)
                .ok()
                .and_then(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| format!("process {pid}")),
        )
    }

    /// The rows of one family's table, `T` being its row type; `None` if
    /// it cannot be read.
    fn table<T: Copy>(family: u32) -> Option<Vec<T>> {
        use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};

        let mut size = 0u32;
        let mut buf: Vec<u64> = Vec::new();
        for _ in 0..4 {
            let ptr = if buf.is_empty() {
                None
            } else {
                Some(buf.as_mut_ptr().cast())
            };
            // SAFETY: `buf` holds `size` bytes (rounded up to u64 words,
            // so aligned for the table), or nothing on the first call.
            let rc = unsafe {
                GetExtendedUdpTable(ptr, &raw mut size, false, family, UDP_TABLE_OWNER_PID, 0)
            };
            if rc == NO_ERROR.0 && !buf.is_empty() {
                break;
            }
            if rc != ERROR_INSUFFICIENT_BUFFER.0 && rc != NO_ERROR.0 {
                tracing::warn!(rc, family, "the UDP table is unreadable");
                return None;
            }
            buf = vec![0u64; (size as usize).div_ceil(8) + 1];
        }
        if buf.is_empty() {
            return None;
        }
        let bytes = buf.len() * 8;
        let base = buf.as_ptr().cast::<u8>();
        // SAFETY: the table starts with its entry count (u32), then its
        // rows (aligned to 4 bytes); never read past the buffer.
        let count = unsafe { base.cast::<u32>().read_unaligned() } as usize;
        let row = std::mem::size_of::<T>();
        Some(
            (0..count)
                .map(|i| 4 + i * row)
                .take_while(|offset| offset + row <= bytes)
                // SAFETY: within the buffer (checked above); unaligned read.
                .map(|offset| unsafe { base.add(offset).cast::<T>().read_unaligned() })
                .collect(),
        )
    }
}
