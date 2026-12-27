//! Measure two portable SpaceLibre ZIP desktops on the same Windows session.
//! No shell registration, file associations or archive operations.
#[cfg(not(windows))]
fn main() {
    eprintln!("This benchmark requires Windows.");
}

#[cfg(windows)]
fn main() {
    use std::{
        env,
        os::windows::io::AsRawHandle,
        process::Command,
        thread::sleep,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
        },
    };
    struct Window {
        pid: u32,
        handle: HWND,
    }
    unsafe extern "system" fn find(hwnd: HWND, arg: LPARAM) -> i32 {
        // SAFETY: EnumWindows calls this synchronously with a live Window pointer.
        let w = unsafe { &mut *(arg as *mut Window) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        // Ignore the temporary windows used by graphics context initialization.
        let mut title = [0u16; 64];
        if pid == w.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            let len = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW(
                    hwnd,
                    title.as_mut_ptr(),
                    title.len() as i32,
                )
            };
            if !title[..len as usize]
                .iter()
                .copied()
                .eq("spacelibre ZIP".encode_utf16())
            {
                return 1;
            }
            w.handle = hwnd;
            return 0;
        }
        1
    }
    let paths: Vec<_> = env::args_os().skip(1).collect();
    assert_eq!(paths.len(), 2, "old.exe new.exe");
    println!("trial,build,exe_bytes,working_bytes,private_bytes,peak_working_bytes");
    for trial in 0..=3 {
        for index in [trial % 2, 1 - trial % 2] {
            let exe = &paths[index];
            let label = ["baseline", "candidate"][index];
            let mut child = Command::new(exe).spawn().unwrap();
            let start = Instant::now();
            let mut window = Window {
                pid: child.id(),
                handle: std::ptr::null_mut(),
            };
            loop {
                assert!(child.try_wait().unwrap().is_none(), "desktop exited early");
                // SAFETY: the callback only accesses window during this call.
                unsafe { EnumWindows(Some(find), std::ptr::addr_of_mut!(window) as LPARAM) };
                if !window.handle.is_null() {
                    break;
                }
                if start.elapsed() > Duration::from_secs(30) {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("no desktop window");
                }
                sleep(Duration::from_millis(30));
            }
            sleep(Duration::from_secs(4));
            let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            counters.cb = size;
            // SAFETY: the live child owns the handle. EX extends the base counter structure.
            let ok = unsafe {
                GetProcessMemoryInfo(
                    child.as_raw_handle(),
                    std::ptr::addr_of_mut!(counters).cast(),
                    size,
                )
            };
            let mut owner = 0;
            unsafe { GetWindowThreadProcessId(window.handle, &mut owner) };
            if owner == child.id() {
                unsafe { PostMessageW(window.handle, WM_CLOSE, 0, 0) };
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while child.try_wait().unwrap().is_none() {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("could not close test desktop");
                }
                sleep(Duration::from_millis(50));
            }
            assert!(child.wait().unwrap().success() && ok != 0 && counters.PrivateUsage > 0);
            println!(
                "{trial},{label},{},{},{},{}",
                std::fs::metadata(exe).unwrap().len(),
                counters.WorkingSetSize,
                counters.PrivateUsage,
                counters.PeakWorkingSetSize
            );
        }
    }
}
