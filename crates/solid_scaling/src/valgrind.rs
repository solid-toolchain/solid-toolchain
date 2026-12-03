//! Valgrind's client requests (`valgrind.h`, `callgrind.h`), the few the instruction meter uses:
//! whether the process runs under Valgrind, and callgrind's "zero the counts" and "dump the counts
//! since, under this label". The magic sequences are valgrind.h's for x86-64 and AArch64 Linux;
//! elsewhere, and outside Valgrind, every request is a no-op answering its default.

/// `VG_USERREQ_TOOL_BASE('C', 'T')`.
const CALLGRIND: u64 = ((b'C' as u64) << 24) | ((b'T' as u64) << 16);
const DUMP_STATS_AT: u64 = CALLGRIND + 3;
const ZERO_STATS: u64 = CALLGRIND + 1;
const RUNNING_ON_VALGRIND: u64 = 0x1001;

#[allow(unused_variables)]
#[inline(always)]
fn request(default: u64, request: u64, a1: u64) -> u64 {
    let args: [u64; 6] = [request, a1, 0, 0, 0, 0];
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    unsafe {
        let mut result = default;
        std::arch::asm!(
            "rol rdi, 3",
            "rol rdi, 13",
            "rol rdi, 61",
            "rol rdi, 51",
            "xchg rbx, rbx",
            in("rax") args.as_ptr(),
            inout("rdx") result,
            options(nostack),
        );
        return result;
    }
    #[cfg(all(target_arch = "aarch64", target_os = "linux"))]
    unsafe {
        let mut result = default;
        std::arch::asm!(
            "ror x12, x12, #3",
            "ror x12, x12, #13",
            "ror x12, x12, #51",
            "ror x12, x12, #61",
            "orr x10, x10, x10",
            in("x4") args.as_ptr(),
            inout("x3") result,
            options(nostack),
        );
        return result;
    }
    #[allow(unreachable_code)]
    default
}

/// Whether the process runs under Valgrind.
pub fn running() -> bool {
    request(0, RUNNING_ON_VALGRIND, 0) != 0
}

/// Callgrind: zero the counts.
pub fn zero() {
    request(0, ZERO_STATS, 0);
}

/// Callgrind: dump the counts since the last zero, under `label` (the dump's `desc:` line).
pub fn dump(label: &str) {
    let label = std::ffi::CString::new(label).expect("no NUL in a label");
    request(0, DUMP_STATS_AT, label.as_ptr() as u64);
}
