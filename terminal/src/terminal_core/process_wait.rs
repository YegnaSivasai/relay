//! Close a local pseudoconsole when its child exits, without parking a thread per process.
use super::Master;
use portable_pty::Child;
use std::{io, thread};

type Process = Box<dyn Child + Send + Sync>;

pub(super) fn wait_for_exit(child: Process, master: Master) -> io::Result<()> {
    #[cfg(windows)]
    let (child, master) = match windows::register(child, master) {
        Ok(()) => return Ok(()),
        Err(pair) => pair,
    };
    // Preserve the blocking wait if a native process handle or wait object is unavailable.
    thread::Builder::new()
        .name("relay-pty-wait".into())
        .spawn(move || {
            let mut child = child;
            let _ = child.wait();
            close_master(&master);
        })?;
    Ok(())
}

pub(super) fn close_master(master: &Master) {
    let closed = master
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    // Closing a pseudoconsole can block while the reader drains its final output.
    drop(closed);
}

#[cfg(windows)]
mod windows {
    use super::{Master, Process, close_master};
    use std::{
        ffi::c_void,
        panic::{AssertUnwindSafe, catch_unwind},
        ptr,
        sync::{Arc, Mutex},
    };
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Threading::{
            CallbackMayRunLong, CloseThreadpoolWait, CreateThreadpoolWait, PTP_CALLBACK_INSTANCE,
            PTP_WAIT, SetThreadpoolWait,
        },
    };

    struct ExitWait {
        // Own the child so its process handle remains valid until the wait is disarmed.
        child: Process,
        master: Master,
        arming: Mutex<()>,
    }

    pub(super) fn register(child: Process, master: Master) -> Result<(), (Process, Master)> {
        let Some(handle) = child
            .as_raw_handle()
            .filter(|handle| !handle.is_null() && *handle != INVALID_HANDLE_VALUE)
        else {
            return Err((child, master));
        };
        let context = Arc::new(ExitWait {
            child,
            master,
            arming: Mutex::new(()),
        });
        let callback_context = Arc::into_raw(Arc::clone(&context));
        // SAFETY: This raw Arc is transferred to the one-shot callback. The wait
        // cannot execute until armed, and on creation failure we reclaim the Arc.
        let wait = unsafe {
            CreateThreadpoolWait(
                Some(on_exit),
                callback_context.cast_mut().cast(),
                ptr::null(),
            )
        };
        if wait == 0 {
            // SAFETY: Creation failed, so no callback can consume this reference.
            drop(unsafe { Arc::from_raw(callback_context) });
            let context = Arc::try_unwrap(context).ok().expect("unregistered wait");
            return Err((context.child, context.master));
        }
        let arming = context.arming.lock().unwrap();
        // SAFETY: The context owns the valid process handle. The arming lock
        // prevents an already-signalled process from closing the wait during registration.
        unsafe { SetThreadpoolWait(wait, handle, ptr::null()) };
        drop(arming);
        Ok(())
    }

    unsafe extern "system" fn on_exit(
        instance: PTP_CALLBACK_INSTANCE,
        context: *mut c_void,
        wait: PTP_WAIT,
        _result: u32,
    ) {
        // Never unwind across the Windows callback boundary.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: Only this one-shot callback consumes the raw Arc from register.
            let context = unsafe { Arc::from_raw(context.cast::<ExitWait>()) };
            let arming = context
                .arming
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            // SAFETY: Registration is complete. The wait is never rearmed and
            // Windows defers freeing it until its outstanding callback returns.
            unsafe {
                SetThreadpoolWait(wait, ptr::null_mut(), ptr::null());
                CloseThreadpoolWait(wait);
                // Pseudoconsole shutdown may block during output draining.
                CallbackMayRunLong(instance);
            }
            drop(arming);
            close_master(&context.master);
        }));
    }
}

#[cfg(all(test, windows))]
#[path = "../../../tests/unit/process_wait.rs"]
mod tests;
