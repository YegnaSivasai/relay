//! Opt-in measurements using disposable sessions, without opening a GPUI window.
use super::{Session, Size};
use anyhow::{Result, ensure};
use std::{
    io,
    mem::size_of,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessTimes},
    },
};

pub(super) const COUNTS: [usize; 3] = [1, 10, 50];

pub(super) fn wait_until(mut ready: impl FnMut() -> bool, message: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready() {
        ensure!(Instant::now() < deadline, "{message}");
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn cpu_ticks() -> Result<u64> {
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: The pseudo-handle is valid and all four output pointers are writable.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    let ticks =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Ok(ticks(kernel) + ticks(user))
}

pub(super) struct Resources {
    private: usize,
    working_set: usize,
    threads: usize,
}

impl Resources {
    pub(super) fn sample() -> Result<Self> {
        let mut memory = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        // SAFETY: PSAPI accepts the extended structure when provided its size.
        if unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                memory.cb,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: The snapshot handle is checked and closed; the entry has
        // the required size and is valid for each enumeration call.
        let threads = unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error().into());
            }
            let pid = GetCurrentProcessId();
            let mut entry = THREADENTRY32 {
                dwSize: size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            let mut count = 0;
            let mut next = Thread32First(snapshot, &mut entry);
            while next != 0 {
                count += usize::from(entry.th32OwnerProcessID == pid);
                entry.dwSize = size_of::<THREADENTRY32>() as u32;
                next = Thread32Next(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
            count
        };
        Ok(Self {
            private: memory.PrivateUsage,
            working_set: memory.WorkingSetSize,
            threads,
        })
    }

    pub(super) fn report(
        &self,
        label: &str,
        count: usize,
        startup: Duration,
        roundtrip: Duration,
    ) -> Result<()> {
        // Sample idle CPU without the marker polling or memory enumeration.
        let begin = Instant::now();
        let cpu_before = cpu_ticks()?;
        thread::sleep(Duration::from_secs(1));
        let cpu_ms = (cpu_ticks()? - cpu_before) as f64 / 10_000.0;
        let idle_ms = begin.elapsed().as_secs_f64() * 1000.0;
        let after = Self::sample()?;
        let mib = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
        println!(
            "{label}: {count} sessions, ready={:.1} ms, roundtrip={:.1} ms, private={:.2} MiB (delta {:+.2}), working_set={:.2} MiB (delta {:+.2}), threads={} (delta {:+}), idle_cpu={:.2}% of one core",
            startup.as_secs_f64() * 1000.0,
            roundtrip.as_secs_f64() * 1000.0,
            mib(after.private),
            mib(after.private) - mib(self.private),
            mib(after.working_set),
            mib(after.working_set) - mib(self.working_set),
            after.threads,
            after.threads as isize - self.threads as isize,
            cpu_ms * 100.0 / idle_ms,
        );
        Ok(())
    }
}

#[test]
#[ignore = "opt-in ConPTY scaling measurement"]
fn local_session_scaling_benchmark() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let cwd = directory.path().to_string_lossy().into_owned();
    let size = Size::checked(80, 24)?;
    for count in COUNTS {
        let baseline = Resources::sample()?;
        let start = Instant::now();
        let sessions = (0..count)
            .map(|_| {
                Session::open_with_transcript(
                    "cmd.exe".into(),
                    ["/d", "/q", "/k", "echo RELAY_READY"]
                        .map(String::from)
                        .into(),
                    cwd.clone(),
                    size,
                    5000,
                    None,
                    None,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        wait_until(
            || {
                sessions
                    .iter()
                    .all(|s| s.find_latest("RELAY_READY").is_some())
            },
            "ConPTY readiness marker timed out",
        )?;
        let startup = start.elapsed();
        let start = Instant::now();
        for session in &sessions {
            // The caret distinguishes actual command output from the echoed input.
            ensure!(
                session.input("echo RELAY^_RESPONSE\r".into())?,
                "ConPTY input queue full"
            );
        }
        wait_until(
            || {
                sessions
                    .iter()
                    .all(|s| s.find_latest("RELAY_RESPONSE").is_some())
            },
            "ConPTY response marker timed out",
        )?;
        baseline.report("ConPTY", count, startup, start.elapsed())?;
        // The first sample can include writer workers with a two-second idle lifetime.
        thread::sleep(Duration::from_secs(2));
        let idle = Resources::sample()?;
        println!(
            "ConPTY: {count} sessions, threads after 3 s idle={} (delta {:+})",
            idle.threads,
            idle.threads as isize - baseline.threads as isize,
        );
        for session in &sessions {
            ensure!(
                session.input("echo RELAY^_FINAL & exit\r".into())?,
                "ConPTY exit queue full"
            );
        }
        wait_until(
            || sessions.iter().all(|s| s.notifications().is_closed()),
            "ConPTY sessions did not exit",
        )?;
        ensure!(
            sessions
                .iter()
                .all(|s| s.find_latest("RELAY_FINAL").is_some()),
            "ConPTY final output was lost on exit"
        );
        drop(sessions);
        thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}
