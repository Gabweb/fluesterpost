//! Each process gets only what its task needs. The kernel enforces it, and no process can undo it.
//!
//! ```text
//! core     starts the recorder and the engine    only local sockets
//! pack     prepares the model, then ends         only the model folder; no sockets, no programs
//! engine   sound in, text out                    reads the packed model at the start, then no files, sockets, programs
//! ```
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "linux")]
mod linux {
    use libc::{
        BPF_ABS, BPF_JEQ, BPF_JGE, BPF_JMP, BPF_JSET, BPF_K, BPF_LD, BPF_RET, BPF_W, SECCOMP_RET_ALLOW,
        SECCOMP_RET_ERRNO, SECCOMP_RET_KILL_PROCESS, c_long, sock_filter, sock_fprog,
    };
    use std::io::{Error, Result};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc000_00b7;
    /// System calls of the x32 kind on x86-64 begin here. Nobody needs them.
    const X32: u32 = 0x4000_0000;
    // Offsets in `seccomp_data`.
    const NUMBER: u32 = 0;
    const ARCHITECTURE: u32 = 4;
    const ARGUMENTS: u32 = 16;

    /// For the engine after it has opened the model: memory, threads, time, and what is open already.
    const WORK: &[c_long] = &[
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_write,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_fstat,
        libc::SYS_lseek,
        libc::SYS_ppoll,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_brk,
        libc::SYS_futex,
        libc::SYS_membarrier,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_sched_yield,
        libc::SYS_sched_getaffinity,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_restart_syscall,
        libc::SYS_clock_gettime,
        libc::SYS_clock_getres,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_getrusage,
        libc::SYS_getrandom,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_set_robust_list,
        libc::SYS_rseq,
        #[cfg(target_arch = "x86_64")]
        libc::SYS_poll,
        // The AMX unit of some CPUs needs a permission.
        #[cfg(target_arch = "x86_64")]
        libc::SYS_arch_prctl,
    ];

    /// More for `pack`. Landlock says for which files.
    const FILES: &[c_long] = &[
        libc::SYS_openat,
        libc::SYS_statx,
        libc::SYS_newfstatat,
        libc::SYS_pread64,
        libc::SYS_pwrite64,
        libc::SYS_ftruncate,
        libc::SYS_fallocate,
        libc::SYS_fsync,
        libc::SYS_fdatasync,
        libc::SYS_fcntl,
        libc::SYS_renameat2,
        libc::SYS_unlinkat,
        #[cfg(target_arch = "x86_64")]
        libc::SYS_rename,
        #[cfg(target_arch = "x86_64")]
        libc::SYS_unlink,
        #[cfg(target_arch = "aarch64")]
        libc::SYS_renameat,
    ];

    const fn step(code: u32, k: u32, yes: u8, no: u8) -> sock_filter {
        sock_filter { code: code as u16, jt: yes, jf: no, k }
    }
    const fn load(offset: u32) -> sock_filter {
        step(BPF_LD | BPF_W | BPF_ABS, offset, 0, 0)
    }
    /// The lower half of an argument.
    const fn argument(number: u32) -> sock_filter {
        load(ARGUMENTS + 8 * number)
    }
    /// If equal, go on with the next step, else jump over `skip` steps.
    const fn equal(value: u32, skip: u8) -> sock_filter {
        step(BPF_JMP | BPF_JEQ | BPF_K, value, 0, skip)
    }
    const fn any_bit(bits: u32, skip: u8) -> sock_filter {
        step(BPF_JMP | BPF_JSET | BPF_K, bits, 0, skip)
    }
    const fn give(result: u32) -> sock_filter {
        step(BPF_RET | BPF_K, result, 0, 0)
    }
    const ALLOW: sock_filter = give(SECCOMP_RET_ALLOW);
    const REFUSE: sock_filter = give(SECCOMP_RET_ERRNO | libc::EACCES as u32);

    /// Steps for one system call. They end with a result.
    fn rule(filter: &mut Vec<sock_filter>, number: c_long, steps: &[sock_filter]) {
        filter.push(equal(number as u32, steps.len() as u8));
        filter.extend(steps);
    }

    fn start_filter() -> Vec<sock_filter> {
        vec![
            load(ARCHITECTURE),
            step(BPF_JMP | BPF_JEQ | BPF_K, ARCH, 1, 0),
            give(SECCOMP_RET_KILL_PROCESS),
            load(NUMBER),
            step(BPF_JMP | BPF_JGE | BPF_K, X32, 0, 1),
            REFUSE,
        ]
    }

    fn set_filter(mut filter: Vec<sock_filter>) -> Result<()> {
        let program = sock_fprog { len: filter.len() as u16, filter: filter.as_mut_ptr() };
        // SAFETY: the kernel only reads `program`, which lives until the end of the function.
        done(unsafe { libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &raw const program) }.into())?;
        Ok(())
    }

    fn done(result: c_long) -> Result<c_long> {
        if result < 0 { Err(Error::last_os_error()) } else { Ok(result) }
    }

    /// First call in each process. No program that it starts gets more rights, and a crash writes no memory with speech to
    /// the disk.
    pub fn begin() -> Result<()> {
        // SAFETY: numbers only.
        unsafe {
            done(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;
            done(libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0).into())?;
        }
        Ok(())
    }

    /// Refuses each socket that is not local, also for programs that this process starts.
    pub fn block_network() -> Result<()> {
        let mut filter = start_filter();
        rule(&mut filter, libc::SYS_socket, &[argument(0), equal(libc::AF_UNIX as u32, 1), ALLOW, REFUSE]);
        // It can open sockets without the system call for it.
        rule(&mut filter, libc::SYS_io_uring_setup, &[REFUSE]);
        filter.push(ALLOW);
        set_filter(filter)
    }

    /// Refuses all system calls that are not on the list. Call it before the first thread starts.
    pub fn only_work(files: bool) -> Result<()> {
        let mut filter = start_filter();
        for &number in WORK.iter().chain(if files { FILES } else { &[] }) {
            rule(&mut filter, number, &[ALLOW]);
        }
        // New code can not come into the process.
        for number in [libc::SYS_mmap, libc::SYS_mprotect] {
            rule(&mut filter, number, &[argument(2), any_bit(libc::PROT_EXEC as u32, 1), REFUSE, ALLOW]);
        }
        // Threads, but no processes. The filter can not look into the arguments of `clone3`: without it, the C library
        // takes `clone`.
        rule(&mut filter, libc::SYS_clone3, &[give(SECCOMP_RET_ERRNO | libc::ENOSYS as u32)]);
        rule(&mut filter, libc::SYS_clone, &[argument(0), any_bit(libc::CLONE_THREAD as u32, 1), ALLOW, REFUSE]);
        // Only for itself: to abort, and to ask for its limits.
        rule(&mut filter, libc::SYS_tgkill, &[argument(0), equal(std::process::id(), 1), ALLOW, REFUSE]);
        rule(&mut filter, libc::SYS_prlimit64, &[argument(0), equal(0, 1), ALLOW, REFUSE]);
        filter.push(REFUSE);
        set_filter(filter)
    }

    // Rights of Landlock, see linux/landlock.h.
    const WRITE: u64 = 1 << 1;
    const READ: u64 = 1 << 2;
    const LIST: u64 = 1 << 3;
    const REMOVE: u64 = 1 << 5;
    const CREATE: u64 = 1 << 8;
    const TRUNCATE: u64 = 1 << 14;

    pub enum Access<'a> {
        Nothing,
        ReadFile(&'a Path),
        Folder(&'a Path),
    }

    #[repr(C)]
    struct Ruleset {
        files: u64,
        network: u64,
    }

    #[repr(C, packed)]
    struct PathRule {
        allowed: u64,
        parent: i32,
    }

    /// Takes away all files but these. A second call can only take away more. Call it before the first thread starts.
    pub fn only_files(access: &Access) -> Result<()> {
        // SAFETY: with this flag the kernel only returns its version.
        let version = done(unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, 0, 0, 1) })?;
        // Each version knows more rights, and refuses those that it does not know.
        let (files, size) = match version {
            1 => ((1 << 13) - 1, 8),
            2 => ((1 << 14) - 1, 8),
            3 => ((1 << 15) - 1, 8),
            _ => ((1 << 15) - 1, 16),
        };
        let handled: u64 = files;
        let rules = Ruleset { files: handled, network: 0b11 };
        // SAFETY: the kernel reads `size` bytes of `rules`, and the descriptor is new and has no other owner.
        let ruleset = unsafe {
            let number = done(libc::syscall(libc::SYS_landlock_create_ruleset, &raw const rules, size as usize, 0))?;
            OwnedFd::from_raw_fd(number as i32)
        };
        let allowed = match access {
            Access::Nothing => None,
            Access::ReadFile(path) => Some((path, READ)),
            Access::Folder(path) => Some((path, READ | LIST | WRITE | CREATE | REMOVE | TRUNCATE)),
        };
        if let Some((path, rights)) = allowed {
            let parent =
                std::fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_CLOEXEC).open(path)?;
            let rule = PathRule { allowed: rights & handled, parent: parent.as_raw_fd() };
            // SAFETY: the kernel only reads `rule`. 1 is the type for a path.
            done(unsafe { libc::syscall(libc::SYS_landlock_add_rule, ruleset.as_raw_fd(), 1, &raw const rule, 0) })?;
        }
        // SAFETY: numbers only.
        done(unsafe { libc::syscall(libc::SYS_landlock_restrict_self, ruleset.as_raw_fd(), 0) })?;
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::net::{TcpListener, UdpSocket};
    use std::os::unix::net::UnixStream;
    use std::process::Command;

    /// Runs `check` in a process of its own: another test binary call with this name.
    fn alone(name: &str, check: impl FnOnce()) {
        if std::env::var("ALONE").is_ok_and(|now| now == name) {
            begin().unwrap();
            check();
            println!("CHECKED");
            // The test harness would need rights that are gone.
            std::process::exit(0);
        }
        let run = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture", "--test-threads=1", &format!("sandbox::tests::{name}")])
            .env("ALONE", name)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && text.contains("CHECKED"), "{text}\n{}", String::from_utf8_lossy(&run.stderr));
    }

    fn no_network() {
        assert!(TcpListener::bind("127.0.0.1:0").is_err());
        assert!(TcpListener::bind("[::1]:0").is_err());
        assert!(UdpSocket::bind("127.0.0.1:0").is_err());
    }

    #[test]
    fn core_has_only_local_sockets() {
        alone("core_has_only_local_sockets", || {
            block_network().unwrap();
            no_network();
            assert!(UnixStream::pair().is_ok());
            assert_eq!(Command::new("echo").arg("ok").output().unwrap().stdout, b"ok\n");
        });
    }

    #[test]
    fn pack_has_only_its_folder() {
        alone("pack_has_only_its_folder", || {
            let folder = std::env::temp_dir().join(format!("fluesterpost-sandbox-{}", std::process::id()));
            let (inside, outside) = (folder.join("in"), folder.join("out"));
            std::fs::create_dir_all(&inside).unwrap();
            std::fs::write(&outside, "secret").unwrap();
            only_files(&Access::Folder(&inside)).unwrap();
            only_work(true).unwrap();
            std::fs::write(inside.join("a"), "text").unwrap();
            std::fs::rename(inside.join("a"), inside.join("b")).unwrap();
            assert_eq!(std::fs::read(inside.join("b")).unwrap(), b"text");
            std::fs::remove_file(inside.join("b")).unwrap();
            assert!(std::fs::read(&outside).is_err());
            assert!(std::fs::write(&outside, "changed").is_err());
            assert!(std::fs::write(folder.join("new"), "").is_err());
            assert!(std::fs::read("/etc/passwd").is_err());
            assert!(std::fs::read_dir("/").is_err());
            no_network();
            assert!(UnixStream::pair().is_err());
            assert!(Command::new("echo").spawn().is_err());
        });
    }

    #[test]
    fn engine_has_nothing_but_its_model() {
        alone("engine_has_nothing_but_its_model", || {
            let file = std::env::temp_dir().join(format!("fluesterpost-model-{}", std::process::id()));
            std::fs::write(&file, "weights").unwrap();
            only_files(&Access::ReadFile(&file)).unwrap();
            assert_eq!(std::fs::read(&file).unwrap(), b"weights");
            assert!(std::fs::write(&file, "changed").is_err());
            assert!(std::fs::read("/etc/passwd").is_err());
            only_files(&Access::Nothing).unwrap();
            assert!(std::fs::read(&file).is_err());
            only_work(false).unwrap();
            assert!(std::fs::read(&file).is_err());
            assert!(std::fs::read("/etc/passwd").is_err());
            no_network();
            assert!(UnixStream::pair().is_err());
            assert!(Command::new("echo").spawn().is_err());
            // SAFETY: calls that must fail, with numbers and null only.
            unsafe {
                assert_eq!(libc::fork(), -1);
                assert_eq!(libc::kill(libc::getppid(), 0), -1);
                let new = |rights| {
                    libc::mmap(std::ptr::null_mut(), 4096, rights, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0)
                };
                assert_eq!(new(libc::PROT_READ | libc::PROT_EXEC), libc::MAP_FAILED);
                assert_ne!(new(libc::PROT_READ | libc::PROT_WRITE), libc::MAP_FAILED);
            }
            // Threads and memory still work.
            let sums: Vec<_> =
                (0..4).map(|i| std::thread::spawn(move || vec![i; 1 << 20].iter().sum::<u64>())).collect();
            assert_eq!(sums.into_iter().map(|sum| sum.join().unwrap()).sum::<u64>(), 6 << 20);
        });
    }
}
