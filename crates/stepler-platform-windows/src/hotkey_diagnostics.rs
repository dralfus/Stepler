use super::{correction_hotkey_enabled, CorrectionMode, GetMessageW, GetModuleHandleW, Msg};
use std::collections::VecDeque;
use std::io::Write;
use std::mem::size_of;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MATCH_MS: u32 = 80;
const GRACE_MS: u32 = 750;
const MAX_EVENTS: usize = 128;
const WM_INPUT: u32 = 0x00ff;
const WM_TIMER: u32 = 0x0113;
const VK_PAUSE: u16 = 0x13;
const VK_CANCEL: u16 = 0x03;

struct RawPause {
    tick: u32,
    released: Option<u32>,
    mode: CorrectionMode,
    foreground: isize,
    key: RawKeyboard,
}

#[derive(Default)]
struct InputEvidence {
    hook_ticks: VecDeque<u32>,
    decisions: VecDeque<(u32, Option<CorrectionMode>)>,
    raw: VecDeque<RawPause>,
}

impl InputEvidence {
    fn match_hook(&mut self, tick: u32) -> bool {
        let nearest = self
            .hook_ticks
            .iter()
            .enumerate()
            .map(|(index, hook)| (index, (hook.wrapping_sub(tick) as i32).unsigned_abs()))
            .filter(|(_, distance)| *distance <= MATCH_MS)
            .min_by_key(|(_, distance)| *distance);
        nearest.is_some_and(|(index, _)| self.hook_ticks.remove(index).is_some())
    }

    fn match_decision(&mut self, sample: &RawPause) -> bool {
        let release = sample.released.unwrap_or(sample.tick);
        let found = self.decisions.iter().position(|(tick, mode)| {
            mode.is_none_or(|mode| mode == sample.mode)
                && (tick.wrapping_sub(sample.tick) as i32) >= -(MATCH_MS as i32)
                && (tick.wrapping_sub(release) as i32) <= MATCH_MS as i32
        });
        found.is_some_and(|index| self.decisions.remove(index).is_some())
    }
}

static INPUT: Mutex<InputEvidence> = Mutex::new(InputEvidence {
    hook_ticks: VecDeque::new(),
    decisions: VecDeque::new(),
    raw: VecDeque::new(),
});
static SIGNALS: Mutex<VecDeque<(Instant, String)>> = Mutex::new(VecDeque::new());

fn push_bounded<T>(queue: &mut VecDeque<T>, value: T) {
    if queue.len() == MAX_EVENTS {
        queue.pop_front();
    }
    queue.push_back(value);
}

pub(super) fn hook_pause(tick: u32) {
    if let Ok(mut input) = INPUT.lock() {
        push_bounded(&mut input.hook_ticks, tick);
    }
}

pub(super) fn hook_decision(mode: Option<CorrectionMode>) {
    if let Ok(mut input) = INPUT.lock() {
        push_bounded(&mut input.decisions, (unsafe { GetTickCount() }, mode));
    }
}

static POST_FAILURES: Mutex<VecDeque<(CorrectionMode, &'static str)>> = Mutex::new(VecDeque::new());

pub(super) fn hook_post_result(mode: CorrectionMode, posted: bool, source: &'static str) {
    hook_decision(Some(mode));
    if !posted {
        if let Ok(mut failures) = POST_FAILURES.lock() {
            push_bounded(&mut failures, (mode, source));
        }
    }
}

pub(super) fn breadcrumb(message: &str) {
    if let Ok(mut signals) = SIGNALS.lock() {
        // Window captions can contain the names of private documents or chats.
        let safe = message.split(" title=").next().unwrap_or(message);
        let safe = safe.split(" expected=").next().unwrap_or(safe);
        push_bounded(&mut signals, (Instant::now(), safe.to_owned()));
    }
}

pub fn record_hotkey_incident(reason: &str, details: &str) {
    let Some(directory) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let path = std::path::PathBuf::from(directory)
        .join("Stepler")
        .join("logs");
    let signals: Vec<_> = SIGNALS
        .lock()
        .map(|signals| {
            signals
                .iter()
                .filter(|(at, _)| at.elapsed() < Duration::from_secs(15))
                .map(|(at, message)| format!("  -{}ms {message}\n", at.elapsed().as_millis()))
                .collect()
        })
        .unwrap_or_default();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let report = format!(
        "timestamp_unix_ms={timestamp} pid={} reason={reason} {details}\n{}",
        std::process::id(),
        signals.concat()
    );
    if let Err(error) = std::fs::create_dir_all(&path).and_then(|_| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path.join("hotkey_incidents.log"))?
            .write_all(report.as_bytes())
    }) {
        eprintln!("Stepler incident log: {error}");
    }
}

pub(super) fn queue_drop(source: &str, mode_id: usize, tick: u32) {
    record_hotkey_incident(
        "hotkey_dropped_from_queue",
        &format!("source={source} mode_id={mode_id} message_tick={tick}"),
    );
}

pub(super) fn dispatched(mode: CorrectionMode, tick: u32) {
    let waited = unsafe { GetTickCount() }.wrapping_sub(tick);
    if waited >= 500 {
        record_hotkey_incident(
            "hotkey_dispatch_delayed",
            &format!("mode={mode:?} waited_ms={waited}"),
        );
    }
}

pub(super) fn start_raw_input() {
    if let Err(error) = std::thread::Builder::new()
        .name("stepler-raw-input".into())
        .spawn(|| {
            if let Err(error) = raw_input_loop() {
                record_hotkey_incident("raw_input_unavailable", &format!("error={error}"));
            }
        })
    {
        record_hotkey_incident("raw_input_unavailable", &format!("error={error}"));
    }
}

fn raw_input_loop() -> std::io::Result<()> {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            -3,
            0,
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    };
    if window == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let result = observe_keyboard(window);
    unsafe { DestroyWindow(window) };
    result
}

fn observe_keyboard(window: isize) -> std::io::Result<()> {
    let device = RawInputDevice {
        usage_page: 1,
        usage: 6,
        flags: 0x100,
        target: window,
    };
    if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RawInputDevice>() as u32) } == 0
        || unsafe { SetTimer(window, 1, 250, 0) } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    breadcrumb("raw_input_ready");
    let mut ctrl = [false; 2];
    let mut message = Msg::default();
    loop {
        match unsafe { GetMessageW(&mut message, 0, 0, 0) } {
            -1 => return Err(std::io::Error::last_os_error()),
            0 => return Ok(()),
            _ => {}
        }
        match message.message {
            WM_INPUT => {
                if let Some(key) = raw_key(message.lparam) {
                    let released = key.flags & 1 != 0;
                    match key.vkey {
                        0x11 | 0xa2 | 0xa3 if key.flags & 4 == 0 => {
                            let right = key.vkey == 0xa3 || key.flags & 2 != 0;
                            ctrl[usize::from(right)] = !released;
                            if released && !ctrl.iter().any(|held| *held) {
                                if let Ok(mut input) = INPUT.lock() {
                                    for raw in &mut input.raw {
                                        raw.released.get_or_insert(message.time);
                                    }
                                }
                            }
                        }
                        VK_PAUSE | VK_CANCEL if !released => {
                            let mode = if key.vkey == VK_CANCEL || ctrl.iter().any(|held| *held) {
                                CorrectionMode::ScrollLock
                            } else {
                                CorrectionMode::Pause
                            };
                            if correction_hotkey_enabled(mode) {
                                breadcrumb(&format!(
                                    "raw_key mode={mode:?} tick={} vk={} scan={} flags=0x{:x}",
                                    message.time, key.vkey, key.make_code, key.flags,
                                ));
                                let sample = RawPause {
                                    tick: message.time,
                                    released: (!ctrl.iter().any(|held| *held))
                                        .then_some(message.time),
                                    mode,
                                    foreground: unsafe { GetForegroundWindow() },
                                    key,
                                };
                                if let Ok(mut input) = INPUT.lock() {
                                    push_bounded(&mut input.raw, sample);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                // Required for foreground WM_INPUT and harmless for INPUTSINK.
                unsafe { DefWindowProcW(window, message.message, message.wparam, message.lparam) };
            }
            WM_TIMER => check_raw_input(),
            _ => {}
        }
    }
}

fn check_raw_input() {
    let failures: Vec<_> = POST_FAILURES
        .lock()
        .map(|mut failures| failures.drain(..).collect())
        .unwrap_or_default();
    for (mode, source) in failures {
        record_hotkey_incident(
            "hotkey_post_failed",
            &format!("mode={mode:?} source={source}"),
        );
    }
    let now = unsafe { GetTickCount() };
    loop {
        let (unmatched, hook_seen) = {
            let Ok(mut input) = INPUT.lock() else { return };
            // Cap the wait for missing releases (disconnect, desktop switch).
            let Some(index) = input.raw.iter().position(|raw| {
                raw.released
                    .is_some_and(|tick| now.wrapping_sub(tick) >= GRACE_MS)
                    || now.wrapping_sub(raw.tick) >= 30_000
            }) else {
                return;
            };
            let Some(sample) = input.raw.remove(index) else {
                return;
            };
            let hook_seen = input.match_hook(sample.tick);
            if input.match_decision(&sample) {
                continue;
            }
            (sample, hook_seen)
        };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(unmatched.foreground, &mut pid) };
        let class = super::window_class_name(unmatched.foreground);
        let reason = if hook_seen {
            "raw_pause_without_hook_decision"
        } else {
            "raw_pause_without_matching_hook"
        };
        record_hotkey_incident(reason, &format!(
            "mode={:?} raw_tick={} vk={} scan={} flags=0x{:x} foreground_hwnd=0x{:x} foreground_pid={pid} foreground_class={class:?}",
            unmatched.mode, unmatched.tick, unmatched.key.vkey, unmatched.key.make_code,
            unmatched.key.flags, unmatched.foreground,
        ));
    }
}

#[repr(C)]
struct RawInputDevice {
    usage_page: u16,
    usage: u16,
    flags: u32,
    target: isize,
}

#[repr(C)]
#[derive(Default)]
struct RawInputHeader {
    kind: u32,
    size: u32,
    device: isize,
    wparam: usize,
}

#[repr(C)]
#[derive(Default)]
struct RawKeyboard {
    make_code: u16,
    flags: u16,
    reserved: u16,
    vkey: u16,
    message: u32,
    info: u32,
}

#[repr(C)]
#[derive(Default)]
struct KeyboardPacket {
    header: RawInputHeader,
    key: RawKeyboard,
}

fn raw_key(input: isize) -> Option<RawKeyboard> {
    let mut packet = KeyboardPacket::default();
    let mut size = size_of::<KeyboardPacket>() as u32;
    let result = unsafe {
        GetRawInputData(
            input,
            0x10000003,
            (&mut packet as *mut KeyboardPacket).cast(),
            &mut size,
            size_of::<RawInputHeader>() as u32,
        )
    };
    (result == (size_of::<RawInputHeader>() + size_of::<RawKeyboard>()) as u32
        && packet.header.kind == 1)
        .then_some(packet.key)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount() -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: isize,
        menu: isize,
        instance: isize,
        parameter: *const std::ffi::c_void,
    ) -> isize;
    fn DestroyWindow(window: isize) -> i32;
    fn RegisterRawInputDevices(devices: *const RawInputDevice, count: u32, size: u32) -> i32;
    fn GetRawInputData(
        input: isize,
        command: u32,
        data: *mut std::ffi::c_void,
        size: *mut u32,
        header_size: u32,
    ) -> u32;
    fn DefWindowProcW(window: isize, message: u32, wparam: usize, lparam: isize) -> isize;
    fn SetTimer(window: isize, id: usize, interval: u32, callback: usize) -> usize;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correlation_is_one_to_one_and_handles_tick_wrap() {
        let mut evidence = InputEvidence::default();
        evidence.hook_ticks.extend([u32::MAX - 8, 55]);
        assert!(evidence.match_hook(0));
        assert!(evidence.match_hook(60));
        assert!(!evidence.match_hook(60));
        evidence.hook_ticks.push_back(20);
        assert!(!evidence.match_hook(300));
    }

    #[test]
    fn ctrl_pause_can_be_dispatched_on_ctrl_release() {
        let mut evidence = InputEvidence::default();
        let sample = RawPause {
            tick: 100,
            released: Some(1_000),
            mode: CorrectionMode::ScrollLock,
            foreground: 0,
            key: RawKeyboard::default(),
        };
        evidence
            .decisions
            .push_back((103, Some(CorrectionMode::Pause)));
        evidence
            .decisions
            .push_back((1_250, Some(CorrectionMode::ScrollLock)));
        assert!(!evidence.match_decision(&sample));
        evidence
            .decisions
            .push_back((1_018, Some(CorrectionMode::ScrollLock)));
        assert!(evidence.match_decision(&sample));
        assert!(!evidence.match_decision(&sample));
    }
}
