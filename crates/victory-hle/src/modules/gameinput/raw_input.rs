//! Opt-in foreground-only native input for general GameInput consumers.
use super::{Hub, KeyState, MouseState, PadState, Value, KEYBOARD, MOUSE, HISTORY, lock, now};
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input as raw;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC_EX, MAPVK_VSC_TO_VK_EX};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;
use windows_sys::core::w;

const NATIVE_HISTORY: usize = 8192;
const ACTIONS: [(&str, u8); 14] = [
    ("Forward", b'W'), ("Back", b'S'), ("Left", b'A'), ("Right", b'D'),
    ("Sprint", 0xA0), ("Jump", 0x20), ("Interact", b'F'), ("Reload", b'R'),
    ("Crouch", 0xA2), ("WeaponWheel", 0x09), ("Aim", 2), ("Fire", 1),
    ("Pause", 0x1B), ("Map", b'M'),
];
const BUTTONS: [u8; 5] = [1, 2, 4, 5, 6];

struct Bindings([u8; 256]);
impl Bindings {
    /// Same-device physical to logical VK remapping, using the Input Lab format.
    fn parse(text: &str) -> Result<Self, String> {
        let mut chosen = ACTIONS.map(|(_, key)| key);
        let mut seen = [false; ACTIONS.len()];
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line == "[Bindings]" { continue; }
            let (name, value) = line.split_once('=').ok_or_else(|| format!("invalid binding: {line}"))?;
            let i = ACTIONS.iter().position(|(n, _)| *n == name.trim())
                .ok_or_else(|| format!("unknown binding: {name}"))?;
            if seen[i] { return Err(format!("duplicate binding: {name}")); }
            seen[i] = true;
            let value = value.trim();
            let code = if let Some(hex) = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
                u8::from_str_radix(hex, 16)
            } else { value.parse::<u8>() }.map_err(|_| format!("invalid VK: {value}"))?;
            let mouse = BUTTONS.contains(&ACTIONS[i].1);
            if (mouse && !BUTTONS.contains(&code))
                || (!mouse && (code < 8 || code == 0xFF || code == 0x70 || (0x10..=0x12).contains(&code))) {
                return Err(format!("invalid or reserved VK for {name}: {value}"));
            }
            chosen[i] = code;
        }
        for (i, &key) in chosen.iter().enumerate() {
            if chosen[..i].contains(&key) { return Err(format!("conflicting VK: {key:#x}")); }
        }
        let mut map = std::array::from_fn(|i| i as u8);
        for (i, &(_, logical)) in ACTIONS.iter().enumerate() {
            if chosen[i] != logical { map[logical as usize] = 0; }
        }
        for (i, &(_, logical)) in ACTIONS.iter().enumerate() { map[chosen[i] as usize] = logical; }
        Ok(Self(map))
    }
    fn logical(&self, key: u8) -> u8 { self.0[key as usize] }
}

// A relative mouse reports displacement; a controller reports angular velocity.
// Accumulate bounded impulses and decay in real time, not in rendered frames.
#[derive(Clone, Copy, Default)]
struct PcOptions {
    keys: bool,
    camera: bool,
    buttons: bool,
    wheel: bool,
    sensitivity: f32,
    invert_y: bool,
    wheel_up: u32,
    wheel_down: u32,
}
impl PcOptions {
    fn from_env() -> Self {
        let enabled = |name| std::env::var_os(name).is_some_and(|v| v == "1");
        let action = |name, default| {
            match std::env::var(name).ok().as_deref() {
                Some("left") => super::LEFT,
                Some("right") => super::RIGHT,
                Some("up") => super::UP,
                Some("down") => super::DOWN,
                Some("lb") => super::LEFT_SHOULDER,
                Some("rb") => super::RIGHT_SHOULDER,
                Some("none") => 0,
                _ => default,
            }
        };
        Self {
            keys: enabled("VICTORY_PC_KEYS"), camera: enabled("VICTORY_PC_CAMERA"),
            buttons: enabled("VICTORY_PC_BUTTONS"), wheel: enabled("VICTORY_PC_WHEEL"),
            sensitivity: std::env::var("VICTORY_PC_SENSITIVITY").ok()
                .and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite() && *v >= 0.1 && *v <= 10.0).unwrap_or(1.0),
            invert_y: enabled("VICTORY_PC_INVERT_Y"),
            wheel_up: action("VICTORY_PC_WHEEL_UP", super::RIGHT),
            wheel_down: action("VICTORY_PC_WHEEL_DOWN", super::LEFT),
        }
    }
}

#[derive(Default)]
struct PcMouse {
    options: PcOptions,
    x: f32,
    y: f32,
    last: u64,
    wheel_queue: VecDeque<u32>,
    wheel_button: u32,
    wheel_deadline: u64,
}
impl PcMouse {
    fn advance(&mut self, at: u64) {
        // Time constant 24 ms; hard neutral after 120 ms of inactivity.
        let elapsed = at.saturating_sub(self.last);
        let decay = if elapsed >= 120_000 { 0.0 } else { (-((elapsed as f32) / 24_000.0)).exp() };
        self.x *= decay;
        self.y *= decay;
        if self.x.abs() < 0.015 { self.x = 0.0; }
        if self.y.abs() < 0.015 { self.y = 0.0; }
        self.last = at;
        // Timed press and gap are separate so consecutive notches are not coalesced.
        if at >= self.wheel_deadline {
            if self.wheel_button != 0 {
                self.wheel_button = 0;
                self.wheel_deadline = at.saturating_add(40_000);
            } else if let Some(button) = self.wheel_queue.pop_front() {
                self.wheel_button = button;
                self.wheel_deadline = at.saturating_add(60_000);
            }
        }
    }
    fn motion(&mut self, dx: i32, dy: i32, steps: i64, at: u64) {
        self.advance(at);
        if self.options.camera {
            let scale = self.options.sensitivity * 0.035;
            self.x = (self.x + dx as f32 * scale).clamp(-1.0, 1.0);
            let sign = if self.options.invert_y { 1.0 } else { -1.0 };
            self.y = (self.y + dy as f32 * scale * sign).clamp(-1.0, 1.0);
        }
        if self.options.wheel && steps != 0 {
            let button = if steps > 0 { self.options.wheel_up } else { self.options.wheel_down };
            if button != 0 {
                for _ in 0..steps.unsigned_abs().min(32) {
                    if self.wheel_queue.len() < 32 { self.wheel_queue.push_back(button); }
                }
                self.advance(at);
            }
        }
    }
    fn output(&self, buttons: u32) -> PadState {
        PadState {
            right_x: self.x, right_y: self.y, buttons: self.wheel_button,
            left_trigger: f32::from(u8::from(self.options.buttons && buttons & 2 != 0)),
            right_trigger: f32::from(u8::from(self.options.buttons && buttons & 1 != 0)),
            ..Default::default()
        }
    }
    fn clear(&mut self) {
        *self = Self { options: self.options, ..Default::default() };
    }
}

struct Capture {
    bindings: Bindings,
    keys: [Option<KeyState>; 256],
    mouse: MouseState,
    remainder: i64,
    next: u64,
    previous: u64,
    packets: u64,
    errors: u64,
    total_ns: u64,
    max_ns: u64,
    report: Instant,
    diagnostics: bool,
    remote_mouse: bool,
    pc: PcMouse,
    keyboard_packets: u64,
    mouse_packets: u64,
    pad_changes: u64,
    motion_packets: u64,
    button_changes: u64,
}
impl Capture {
    fn new(bindings: Bindings, diagnostics: bool) -> Self {
        Self { bindings, keys: [None; 256], mouse: MouseState::default(),
            remainder: 0, next: 0, previous: 0, packets: 0, errors: 0,
            total_ns: 0, max_ns: 0, report: Instant::now(), diagnostics,
            remote_mouse: false,
            pc: PcMouse::default(), keyboard_packets: 0, mouse_packets: 0,
            pad_changes: 0, motion_packets: 0, button_changes: 0 }
    }
    fn keys(&self) -> Vec<KeyState> { self.keys.iter().flatten().copied().collect() }
    fn key(&mut self, physical: u8, scan: u32, down: bool) -> bool {
        let logical = self.bindings.logical(physical);
        if logical < 8 || logical == 0xFF { return false; }
        let slot = &mut self.keys[logical as usize];
        if slot.is_some() == down { return false; }
        *slot = down.then_some(KeyState { virtual_key: logical, scan_code: scan, ..Default::default() });
        true
    }
    fn motion(&mut self, dx: i32, dy: i32, wheel: i16, hwheel: i16) {
        self.mouse.position_x = self.mouse.position_x.saturating_add(i64::from(dx));
        self.mouse.position_y = self.mouse.position_y.saturating_add(i64::from(dy));
        self.mouse.wheel_y = self.mouse.wheel_y.saturating_add(i64::from(wheel));
        self.mouse.wheel_x = self.mouse.wheel_x.saturating_add(i64::from(hwheel));
        let total = self.remainder + i64::from(wheel);
        let steps = total / 120;
        self.remainder = total % 120;
        self.pc.motion(dx, dy, steps, now());
        if dx != 0 || dy != 0 { self.motion_packets = self.motion_packets.saturating_add(1); }
        if steps > 0 { self.next = self.next.saturating_add(steps as u64); }
        if steps < 0 { self.previous = self.previous.saturating_add((-steps) as u64); }
    }
    fn button(&mut self, physical: u8, down: bool) {
        if let Some(i) = BUTTONS.iter().position(|&k| k == self.bindings.logical(physical)) {
            if down { self.mouse.buttons |= 1 << i; } else { self.mouse.buttons &= !(1 << i); }
        }
    }
    fn clear(&mut self) -> bool {
        let changed = self.mouse.buttons != 0 || self.keys.iter().any(Option::is_some)
            || self.pc.output(self.mouse.buttons) != PadState::default() || !self.pc.wheel_queue.is_empty();
        self.pc.clear();
        if self.remote_mouse { super::super::lifecycle::reset_mouse_reference(); }
        self.keys.fill(None);
        self.mouse.buttons = 0;
        self.remainder = 0;
        changed
    }
    fn timing(&mut self, start: Instant) {
        if !self.diagnostics { return; }
        let ns = start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
        self.packets = self.packets.saturating_add(1);
        self.total_ns = self.total_ns.saturating_add(ns);
        self.max_ns = self.max_ns.max(ns);
    }
    fn report(&mut self) {
        if !self.diagnostics || self.report.elapsed() < Duration::from_secs(5) { return; }
        let mean_us = self.total_ns as f64 / self.packets.max(1) as f64 / 1000.0;
        tracing::info!(packets = self.packets, errors = self.errors, mean_us,
            max_us = self.max_ns as f64 / 1000.0, wheel_up = self.next, wheel_down = self.previous,
            keyboard_packets = self.keyboard_packets, mouse_packets = self.mouse_packets,
            motion_packets = self.motion_packets, button_changes = self.button_changes, pad_changes = self.pad_changes,
            stick_x = self.pc.x, stick_y = self.pc.y,
            "raw input publication (not input-to-display latency)");
        self.report = Instant::now();
        self.packets = 0;
        self.total_ns = 0;
        self.max_ns = 0;
        self.keyboard_packets = 0;
        self.mouse_packets = 0;
        self.motion_packets = 0;
        self.button_changes = 0;
        self.pad_changes = 0;
    }
}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);
static RAW_HUB: OnceLock<&'static Hub> = OnceLock::new();

fn allowed() -> bool {
    if victory_gpu::SETTINGS_MENU_OPEN.load(Ordering::Relaxed) { return false; }
    // SAFETY: foreground process query only.
    unsafe {
        let hwnd = wm::GetForegroundWindow();
        if hwnd.is_null() { return false; }
        let mut pid = 0;
        wm::GetWindowThreadProcessId(hwnd, &mut pid);
        pid == GetCurrentProcessId()
    }
}

/// CAPTURE is held by caller. Callback invocation stays on the old pad poll.
fn publish(hub: &Hub, capture: &mut Capture, keys: bool, mouse: bool) {
    let mut state = hub.state();
    let mut events = Vec::new();
    let at = now();
    if keys {
        state.update(&hub.devices, KEYBOARD, Some(Value::Keys(capture.keys())), at, &mut events);
    }
    if mouse { state.update(&hub.devices, MOUSE, Some(Value::Mouse(capture.mouse)), at, &mut events); }
    if state.raw_pad {
        let before = state.slots[super::FALLBACK].sequence;
        state.raw_mouse_pad = capture.pc.output(capture.mouse.buttons);
        state.raw_pad_changed(&hub.devices, hub.one_pad, at, &mut events);
        capture.pad_changes = capture.pad_changes.saturating_add(state.slots[super::FALLBACK].sequence.saturating_sub(before));
    }
    state.pending.extend(events);
}
pub(super) fn refresh_focus(hub: &Hub) {
    if !hub.raw_native.load(Ordering::Acquire) { return; }
    let mut guard = lock(&CAPTURE);
    if let Some(capture) = guard.as_mut() {
        if !allowed() {
            if capture.clear() { publish(hub, capture, true, true); }
        } else {
            let before = capture.pc.output(capture.mouse.buttons);
            let old_mouse = capture.mouse;
            if capture.remote_mouse {
                if let Some((dx, dy)) = super::super::lifecycle::captured_mouse_delta() {
                    if dx != 0 || dy != 0 {
                        capture.motion(dx.clamp(-32768,32767) as i32, dy.clamp(-32768,32767) as i32, 0, 0);
                    }
                }
            }
            capture.pc.advance(now());
            let mouse_changed = capture.mouse != old_mouse;
            if mouse_changed || capture.pc.output(capture.mouse.buttons) != before {
                publish(hub, capture, false, mouse_changed);
            }
        }
        capture.report();
    }
}
pub(super) fn clear_focus() {
    if let Some(hub) = RAW_HUB.get() {
        let mut guard = lock(&CAPTURE);
        if let Some(capture) = guard.as_mut() {
            if capture.clear() { publish(hub, capture, true, true); }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RemoteMouseEvent { Button(u8, bool), Wheel(i16, i16) }

fn remote_mouse_event(message: u32, wp: WPARAM) -> Option<RemoteMouseEvent> {
    use RemoteMouseEvent::*;
    let high = (wp >> 16) as u16;
    Some(match message {
        wm::WM_LBUTTONDOWN | wm::WM_LBUTTONDBLCLK => Button(1, true),
        wm::WM_LBUTTONUP => Button(1, false),
        wm::WM_RBUTTONDOWN | wm::WM_RBUTTONDBLCLK => Button(2, true),
        wm::WM_RBUTTONUP => Button(2, false),
        wm::WM_MBUTTONDOWN | wm::WM_MBUTTONDBLCLK => Button(4, true),
        wm::WM_MBUTTONUP => Button(4, false),
        wm::WM_XBUTTONDOWN | wm::WM_XBUTTONDBLCLK | wm::WM_XBUTTONUP => {
            let button = match high { 1 => 5, 2 => 6, _ => return None };
            Button(button, message != wm::WM_XBUTTONUP)
        }
        wm::WM_MOUSEWHEEL => Wheel(high as i16, 0),
        wm::WM_MOUSEHWHEEL => Wheel(0, high as i16),
        _ => return None,
    })
}

// Called by the title window procedure; no global hook or background input.
pub(super) fn remote_mouse_message(hwnd: HWND, message: u32, wp: WPARAM) {
    let Some(event) = remote_mouse_event(message, wp) else { return; };
    let Some(hub) = RAW_HUB.get() else { return; };
    let mut guard = lock(&CAPTURE);
    let Some(capture) = guard.as_mut().filter(|c| c.remote_mouse) else { return; };
    // SAFETY: only the foreground window (or its child) is accepted.
    if !allowed() || unsafe { wm::GetAncestor(hwnd, wm::GA_ROOT) != wm::GetForegroundWindow() } {
        return;
    }
    let before = capture.mouse;
    match event {
        RemoteMouseEvent::Button(button, down) => capture.button(button, down),
        RemoteMouseEvent::Wheel(y, x) => capture.motion(0, 0, y, x),
    }
    if capture.mouse != before { publish(hub, capture, false, true); }
}

fn packet(lparam: LPARAM) {
    let start = Instant::now();
    let Some(hub) = RAW_HUB.get() else { return; };
    let mut guard = lock(&CAPTURE);
    let Some(capture) = guard.as_mut() else { return; };
    if !allowed() {
        if capture.clear() { publish(hub, capture, true, true); }
        return;
    }
    let mut data = raw::RAWINPUT::default();
    let mut size = size_of::<raw::RAWINPUT>() as u32;
    // SAFETY: aligned storage; validate type and length before reading the union.
    let n = unsafe { raw::GetRawInputData(lparam as raw::HRAWINPUT, raw::RID_INPUT,
        (&raw mut data).cast(), &mut size, size_of::<raw::RAWINPUTHEADER>() as u32) };
    let header = size_of::<raw::RAWINPUTHEADER>() as u32;
    if n == u32::MAX || n < header || n > size_of::<raw::RAWINPUT>() as u32 {
        capture.errors = capture.errors.saturating_add(1);
        return;
    }
    if data.header.dwType == raw::RIM_TYPEKEYBOARD && n >= header + size_of::<raw::RAWKEYBOARD>() as u32 {
        capture.keyboard_packets = capture.keyboard_packets.saturating_add(1);
        let key = unsafe { data.data.keyboard };
        let physical = match key.VKey {
            0x10 => unsafe { MapVirtualKeyW(u32::from(key.MakeCode), MAPVK_VSC_TO_VK_EX) },
            0x11 => if key.Flags & 2 != 0 { 0xA3 } else { 0xA2 },
            0x12 => if key.Flags & 2 != 0 { 0xA5 } else { 0xA4 },
            v => u32::from(v),
        };
        if physical < 255 {
            let logical = capture.bindings.logical(physical as u8);
            let scan = if physical != u32::from(logical) || key.MakeCode == 0 {
                unsafe { MapVirtualKeyW(u32::from(logical), MAPVK_VK_TO_VSC_EX) }
            } else {
                u32::from(key.MakeCode) | if key.Flags & 2 != 0 { 0xE000 } else if key.Flags & 4 != 0 { 0xE100 } else { 0 }
            };
            if capture.key(physical as u8, scan, key.Flags & 1 == 0) {
                publish(hub, capture, true, false);
            }
        }
    } else if data.header.dwType == raw::RIM_TYPEMOUSE && n >= header + size_of::<raw::RAWMOUSE>() as u32 {
        // RDP cursor sampling and window messages are the sole mouse
        // source in remote mode, even if the session also sends raw input.
        if capture.remote_mouse { return; }
        capture.mouse_packets = capture.mouse_packets.saturating_add(1);
        let mouse = unsafe { data.data.mouse };
        let pair = unsafe { mouse.Anonymous.Anonymous };
        let flags = pair.usButtonFlags;
        let wheel = pair.usButtonData as i16;
        let (dx, dy) = if mouse.usFlags & raw::MOUSE_MOVE_ABSOLUTE == 0 { (mouse.lLastX, mouse.lLastY) } else { (0, 0) };
        let before = capture.mouse;
        capture.motion(dx, dy, if flags & 0x0400 != 0 { wheel } else { 0 },
            if flags & 0x0800 != 0 { wheel } else { 0 });
        if capture.mouse != before { publish(hub, capture, false, true); }
        for (i, &button) in BUTTONS.iter().enumerate() {
            // Separate down/up publications retain even a same-packet tap.
            for (mask, down) in [(1u16 << (2*i), true), (2u16 << (2*i), false)] {
                if flags & mask != 0 {
                    let before = capture.mouse;
                    capture.button(button, down);
                    if capture.mouse != before {
                        capture.button_changes = capture.button_changes.saturating_add(1);
                        publish(hub, capture, false, true);
                    }
                }
            }
        }
    }
    capture.timing(start);
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == wm::WM_INPUT {
        if wp & 0xff == 0 { packet(lp); } // RIM_INPUT, not background
    } else if msg == wm::WM_INPUT_DEVICE_CHANGE && wp == 2 {
        clear_focus();
    }
    // DefWindowProc handles raw input cleanup.
    unsafe { wm::DefWindowProcW(hwnd, msg, wp, lp) }
}
fn activate(hub: &'static Hub, capture: Capture, raw_pad: bool) {
    let mut guard = lock(&CAPTURE);
    let _ = RAW_HUB.set(hub);
    let pc_keys = capture.pc.options.keys;
    *guard = Some(capture);
    let mut state = hub.state();
    state.raw_pc_keys = pc_keys;
    state.raw_mouse_pad = PadState::default();
    state.slots[KEYBOARD].history_limit = NATIVE_HISTORY;
    state.slots[MOUSE].history_limit = NATIVE_HISTORY;
    state.raw_pad = raw_pad;
    if raw_pad {
        state.slots[super::FALLBACK].history_limit = NATIVE_HISTORY;
    }
    let mut events = Vec::new();
    let at = now();
    state.update(&hub.devices, KEYBOARD, Some(Value::Keys(Vec::new())), at, &mut events);
    state.update(&hub.devices, MOUSE, Some(Value::Mouse(MouseState::default())), at, &mut events);
    state.raw_pad_changed(&hub.devices, hub.one_pad, at, &mut events);
    state.pending.extend(events);
    hub.raw_native.store(true, Ordering::Release);
}
fn deactivate(hub: &'static Hub) {
    let mut guard = lock(&CAPTURE);
    if let Some(capture) = guard.as_mut() {
        capture.clear();
        publish(hub, capture, true, true);
    }
    *guard = None;
    let mut state = hub.state();
    state.raw_pad = false;
    state.raw_pc_keys = false;
    state.raw_mouse_pad = PadState::default();
    for i in [KEYBOARD, MOUSE, super::FALLBACK] {
        state.slots[i].history_limit = HISTORY;
        while state.slots[i].history.len() > HISTORY { state.slots[i].history.pop_front(); }
    }
    hub.raw_native.store(false, Ordering::Release);
}
pub(super) fn start(hub: &'static Hub) {
    if std::env::var_os("VICTORY_RAW_INPUT").is_none_or(|v| v != "1") { return; }
    let bindings = (|| -> Result<Bindings, String> {
        let text = match std::env::var_os("VICTORY_RAW_BINDINGS") {
            Some(path) => std::fs::read_to_string(path).map_err(|e| e.to_string())?,
            None => String::new(),
        };
        Bindings::parse(&text)
    })();
    let bindings = match bindings {
        Ok(b) => b,
        Err(e) => { tracing::warn!(%e, "raw input bindings rejected; legacy input retained"); return; }
    };
    let diagnostics = std::env::var_os("VICTORY_RAW_INPUT_DIAGNOSTICS").is_some_and(|v| v == "1");
    let raw_pad = std::env::var_os("VICTORY_RAW_PAD").is_some_and(|v| v == "1");
    let result = std::thread::Builder::new().name("victory-raw-input".into()).spawn(move || {
        // SAFETY: own message-only window and message loop.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = w!("VIctoryNativeRawInput");
            let wc = wm::WNDCLASSW { lpfnWndProc: Some(window), hInstance: instance,
                lpszClassName: class, ..Default::default() };
            if wm::RegisterClassW(&wc) == 0 {
                tracing::warn!("raw input class registration failed; legacy input retained"); return;
            }
            let hwnd = wm::CreateWindowExW(0, class, class, 0, 0, 0, 0, 0,
                wm::HWND_MESSAGE, std::ptr::null_mut(), instance, std::ptr::null());
            if hwnd.is_null() {
                tracing::warn!("raw input window creation failed; legacy input retained"); return;
            }
            // No INPUTSINK or NOLEGACY. Registration is process-wide by usage.
            let devices = [2u16, 6u16].map(|usage| raw::RAWINPUTDEVICE {
                usUsagePage: 1, usUsage: usage, dwFlags: raw::RIDEV_DEVNOTIFY, hwndTarget: hwnd,
            });
            if raw::RegisterRawInputDevices(devices.as_ptr(), 2, size_of::<raw::RAWINPUTDEVICE>() as u32) == 0 {
                tracing::warn!("raw input device registration failed; legacy input retained");
                wm::DestroyWindow(hwnd); return;
            }
            let mut capture = Capture::new(bindings, diagnostics);
            if raw_pad { capture.pc.options = PcOptions::from_env(); }
            capture.remote_mouse = std::env::var_os("VICTORY_REMOTE_MOUSE").is_some_and(|v| v == "1");
            let remote_mouse = capture.remote_mouse;
            let pc = capture.pc.options;
            activate(hub, capture, raw_pad);
            tracing::info!(raw_pad, remote_mouse, pc_keys = pc.keys, pc_camera = pc.camera, pc_buttons = pc.buttons,
                pc_wheel = pc.wheel, sensitivity = pc.sensitivity, invert_y = pc.invert_y,
                wheel_up = pc.wheel_up, wheel_down = pc.wheel_down,
                "native input active (foreground only; remote mode uses cursor and window mouse messages)");
            let mut msg = wm::MSG::default();
            while wm::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                wm::DispatchMessageW(&msg);
            }
            deactivate(hub);
            wm::DestroyWindow(hwnd);
            tracing::warn!("raw input thread exited; legacy input restored");
        }
    });
    if let Err(e) = result { tracing::warn!(%e, "raw input thread unavailable; legacy input retained"); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_motion_is_bounded_and_neutralises() {
        let mut pc = PcMouse { options: PcOptions { camera: true, sensitivity: 1.0, ..Default::default() }, ..Default::default() };
        pc.motion(100, -20, 0, 1_000);
        assert_eq!(pc.x, 1.0);
        assert!(pc.y > 0.0);
        pc.advance(25_000);
        assert!(pc.x > 0.0 && pc.x < 1.0);
        pc.advance(145_000);
        assert_eq!((pc.x, pc.y), (0.0, 0.0));
        pc.options.invert_y = true;
        pc.motion(0, 10, 0, 146_000);
        assert!(pc.y > 0.0);
        pc.clear();
        assert_eq!(pc.output(0), PadState::default());
    }
    #[test]
    fn mouse_buttons_and_wheel_are_independent_and_release() {
        let mut pc = PcMouse { options: PcOptions { buttons: true, wheel: true, wheel_up: super::super::RIGHT,
            wheel_down: super::super::LEFT, ..Default::default() }, ..Default::default() };
        assert_eq!(pc.output(3).left_trigger, 1.0);
        assert_eq!(pc.output(3).right_trigger, 1.0);
        assert_eq!(pc.output(0).right_trigger, 0.0);
        pc.motion(0, 0, 1, 1_000);
        pc.motion(0, 0, -1, 2_000);
        assert_eq!(pc.output(0).buttons, super::super::RIGHT);
        pc.advance(61_000);
        assert_eq!(pc.output(0).buttons, 0);
        pc.advance(101_000);
        assert_eq!(pc.output(0).buttons, super::super::LEFT);
        pc.clear();
        assert_eq!(pc.output(0), PadState::default());
        assert!(pc.wheel_queue.is_empty());
    }
    #[test]
    fn binding_defaults_and_remap() {
        let b = Bindings::parse("[Bindings]\nInteract=0x47\n").unwrap();
        assert_eq!(b.logical(b'G'), b'F');
        assert_eq!(b.logical(b'F'), 0);
        assert_eq!(b.logical(b'W'), b'W');
        assert!(Bindings::parse("Interact=0x57").is_err());
        assert!(Bindings::parse("Aim=0x46").is_err());
        assert!(Bindings::parse("Jump=0x70").is_err());
        assert!(Bindings::parse("Map=0x4D\nMap=0x4E").is_err());
    }
    #[test]
    fn wheel_notches_focus_and_motion() {
        let mut c = Capture::new(Bindings::parse("").unwrap(), false);
        c.motion(9, -8, 60, 0);
        assert_eq!((c.next, c.previous, c.remainder), (0, 0, 60));
        c.motion(0, 0, 180, 120);
        c.motion(0, 0, -120, 0);
        assert_eq!((c.next, c.previous, c.remainder), (2, 1, 0));
        assert_eq!((c.mouse.position_x, c.mouse.position_y, c.mouse.wheel_y, c.mouse.wheel_x), (9, -8, 120, 120));
        assert!(c.key(9, 15, true));
        assert!(!c.key(9, 15, true));
        c.button(1, true);
        c.motion(0, 0, 30, 0);
        assert!(c.clear());
        assert!(c.keys().is_empty());
        assert_eq!((c.mouse.buttons, c.remainder, c.next, c.previous), (0, 0, 2, 1));
    }
    #[test]
    fn short_press_changes_not_coalesced() {
        let mut c = Capture::new(Bindings::parse("").unwrap(), false);
        assert!(c.key(b'W', 0x11, true));
        assert_eq!(c.keys().len(), 1);
        assert!(c.key(b'W', 0x11, false));
        assert!(c.keys().is_empty());
        c.button(1, true);
        assert_eq!(c.mouse.buttons, 1);
        c.button(1, false);
        assert_eq!(c.mouse.buttons, 0);
    }
}

#[cfg(test)]
#[test]
fn remote_mouse_messages_preserve_buttons_and_signed_wheel() {
    use RemoteMouseEvent::*;
    assert_eq!(remote_mouse_event(wm::WM_LBUTTONDOWN, 0), Some(Button(1,true)));
    assert_eq!(remote_mouse_event(wm::WM_LBUTTONUP, 0), Some(Button(1,false)));
    assert_eq!(remote_mouse_event(wm::WM_RBUTTONDBLCLK, 0), Some(Button(2,true)));
    assert_eq!(remote_mouse_event(wm::WM_XBUTTONUP, 2 << 16), Some(Button(6,false)));
    assert_eq!(remote_mouse_event(wm::WM_MOUSEWHEEL, (120usize)<<16), Some(Wheel(120,0)));
    assert_eq!(remote_mouse_event(wm::WM_MOUSEWHEEL, ((-120i16) as u16 as usize)<<16), Some(Wheel(-120,0)));
    assert_eq!(remote_mouse_event(wm::WM_MOUSEHWHEEL, (120usize)<<16), Some(Wheel(0,120)));
    assert_eq!(remote_mouse_event(wm::WM_MOUSEMOVE, 0), None);
}
