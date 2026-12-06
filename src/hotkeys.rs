use std::{
    cell::{Cell, RefCell},
    fmt, io,
    mem::size_of,
    str::FromStr,
};
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

const MODIFIERS: [(u32, &str); 4] = [
    (MOD_CONTROL, "Ctrl"),
    (MOD_ALT, "Alt"),
    (MOD_SHIFT, "Shift"),
    (MOD_WIN, "Win"),
];
// Family flags keep their Win32 values for existing settings and RegisterHotKey.
const SIDES: [(u32, &str, u16, u32); 8] = [
    (1 << 4, "LCtrl", VK_LCONTROL, MOD_CONTROL),
    (1 << 5, "LAlt", VK_LMENU, MOD_ALT),
    (1 << 6, "LShift", VK_LSHIFT, MOD_SHIFT),
    (1 << 7, "LWin", VK_LWIN, MOD_WIN),
    (1 << 8, "RCtrl", VK_RCONTROL, MOD_CONTROL),
    (1 << 9, "RAlt", VK_RMENU, MOD_ALT),
    (1 << 10, "RShift", VK_RSHIFT, MOD_SHIFT),
    (1 << 11, "RWin", VK_RWIN, MOD_WIN),
];
fn modifiers() -> impl Iterator<Item = (u32, &'static str)> {
    MODIFIERS
        .into_iter()
        .chain(SIDES.iter().map(|&(flag, name, _, _)| (flag, name)))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tap {
    #[default]
    Single,
    Main,
    Modifier(u32),
}
pub const DEFAULT: Shortcut = Shortcut {
    mods: MOD_CONTROL,
    key: VK_F9,
    tap: Tap::Single,
};
pub const FALLBACK: Shortcut = Shortcut {
    mods: MOD_CONTROL | MOD_SHIFT,
    key: VK_F9,
    tap: Tap::Single,
};
const EXTRA_KEYS: &[(u16, &str)] = &[
    (VK_SPACE, "Space"),
    (VK_RETURN, "Enter"),
    (VK_BACK, "Backspace"),
    (VK_DELETE, "Delete"),
    (VK_INSERT, "Insert"),
    (VK_HOME, "Home"),
    (VK_END, "End"),
    (VK_PRIOR, "PageUp"),
    (VK_NEXT, "PageDown"),
    (VK_LEFT, "Left"),
    (VK_UP, "Up"),
    (VK_RIGHT, "Right"),
    (VK_DOWN, "Down"),
];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shortcut {
    pub mods: u32,
    pub key: u16,
    pub tap: Tap,
}
impl Tap {
    fn contains(self, other: Self) -> bool {
        match (self, other) {
            (Self::Modifier(mask), Self::Modifier(flag)) => mask & flag != 0,
            _ => self == other,
        }
    }
}
impl Shortcut {
    fn key_name(self) -> String {
        match self.key {
            VK_F1..=VK_F24 => format!("F{}", self.key - VK_F1 + 1),
            0x30..=0x39 | 0x41..=0x5a => char::from(self.key as u8).to_string(),
            key => EXTRA_KEYS
                .iter()
                .find(|(k, _)| *k == key)
                .map_or(String::new(), |(_, s)| s.to_string()),
        }
    }
    pub fn enhanced(self) -> bool {
        self.mods & !15 != 0 || self.key == 0 || self.tap != Tap::Single
    }
    pub fn validate(self) -> Result<(), String> {
        if self.mods & !0xfff != 0 || self.key != 0 && self.key_name().is_empty() {
            return Err("不支持这个组合键。".into());
        }
        if self.key == VK_F12 {
            return Err("请选用 F12 以外的按键。".into());
        }
        if self.mods == 0 && self.key == 0 {
            return Err("请选择至少一个按键。".into());
        }
        if self.mods == 0 && self.tap == Tap::Single && !(VK_F1..=VK_F24).contains(&self.key) {
            return Err("普通键单击需要搭配修饰键，或改用双击。".into());
        }
        if SIDES
            .iter()
            .any(|&(side, _, _, family)| self.mods & side != 0 && self.mods & family != 0)
        {
            return Err("同一修饰键请选择任意侧或具体的一侧。".into());
        }
        if matches!(self.tap, Tap::Main) && self.key == 0
            || matches!(self.tap,Tap::Modifier(f) if f==0 || f & !self.mods != 0)
        {
            return Err("双击键必须包含在组合中。".into());
        }
        Ok(())
    }
}
impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        for (flag, name) in modifiers() {
            if self.mods & flag != 0 {
                parts.push(name.to_owned());
                if self.tap.contains(Tap::Modifier(flag)) {
                    parts.push(name.to_owned());
                }
            }
        }
        if self.key != 0 {
            parts.push(self.key_name());
            if self.tap == Tap::Main {
                parts.push(self.key_name());
            }
        }
        f.write_str(&parts.join("+"))
    }
}
impl FromStr for Shortcut {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        let mut result = Self {
            mods: 0,
            key: 0,
            tap: Tap::Single,
        };
        let mut tokens = s.split('+').map(str::trim).peekable();
        while let Some(part) = tokens.next() {
            let bare = part.strip_suffix("×2").unwrap_or(part);
            let component =
                if let Some((flag, _)) = modifiers().find(|(_, n)| n.eq_ignore_ascii_case(bare)) {
                    if result.mods & flag != 0 {
                        return Err(());
                    }
                    result.mods |= flag;
                    Tap::Modifier(flag)
                } else {
                    if result.key != 0 {
                        return Err(());
                    }
                    result.key = (0x30..=0x39)
                        .chain(0x41..=0x5a)
                        .chain(VK_F1..=VK_F24)
                        .chain(EXTRA_KEYS.iter().map(|(k, _)| *k))
                        .find(|&k| {
                            Self { key: k, ..DEFAULT }
                                .key_name()
                                .eq_ignore_ascii_case(bare)
                        })
                        .ok_or(())?;
                    Tap::Main
                };
            let doubled = bare != part
                || tokens
                    .next_if(|next| next.eq_ignore_ascii_case(bare))
                    .is_some();
            if doubled {
                result.tap = match (result.tap, component) {
                    (Tap::Single, c) => c,
                    (Tap::Modifier(mask), Tap::Modifier(f)) => Tap::Modifier(mask | f),
                    _ => return Err(()),
                };
            }
        }
        result.validate().map_err(|_| ())?;
        Ok(result)
    }
}

fn raw_keyboard(hwnd: HWND, enable: bool) -> Result<(), String> {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: if enable {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: if enable { hwnd } else { std::ptr::null_mut() },
    };
    if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        return Err(format!("无法设置键盘手势：{}", io::Error::last_os_error()));
    }
    Ok(())
}
fn physical_key(vk: u16, scan: u16, flags: u16) -> u16 {
    match vk {
        VK_SHIFT if scan == 0x36 => VK_RSHIFT,
        VK_SHIFT => VK_LSHIFT,
        VK_CONTROL if flags & 2 != 0 => VK_RCONTROL,
        VK_CONTROL => VK_LCONTROL,
        VK_MENU if flags & 2 != 0 => VK_RMENU,
        VK_MENU => VK_LMENU,
        k => k,
    }
}
/// Foreground editor only. The draft is the union of overlapping physical keys;
/// releasing a key never erases the chord the user has just played.
#[derive(Default)]
pub struct Recorder {
    navigating: bool,
    held_mods: u32,
    held_key: u16,
    draft: Option<Shortcut>,
    presses: [Option<(u16, u32)>; 9],
}
pub enum RecordResult {
    Pass,
    Handled,
    Draft(Shortcut),
    MixedDouble,
}
impl Recorder {
    pub fn key(
        &mut self,
        vk: u16,
        bits: isize,
        down: bool,
        time: u32,
        interval: u32,
    ) -> RecordResult {
        let extended = ((bits as u32 >> 24) & 1) * 2;
        let vk = physical_key(vk, ((bits as u32 >> 16) & 255) as u16, extended as u16);
        let side = SIDES.iter().position(|&(_, _, k, _)| k == vk);
        let flag = side.map_or(0, |i| SIDES[i].0);
        let slot = side.unwrap_or(8);
        // After Tab, Enter/Space activate the focused control. With the editor focused
        // they are ordinary recordable keys, just like letters and function keys.
        if vk == VK_TAB {
            self.navigating = true;
            self.presses = [None; 9];
            return RecordResult::Pass;
        }
        if self.navigating && self.held_mods == 0 && matches!(vk, VK_RETURN | VK_SPACE) {
            return RecordResult::Pass;
        }
        if flag == 0 && (Shortcut { key: vk, ..DEFAULT }.key_name().is_empty()) {
            self.presses = [None; 9];
            return RecordResult::Pass;
        }
        if down {
            self.navigating = false;
        }
        if !down {
            if flag != 0 {
                self.held_mods &= !flag;
            } else if vk == self.held_key {
                self.held_key = 0;
            }
            return RecordResult::Handled;
        }
        // Win32's previous-state bit is shared between the two sides of a modifier.
        if (flag == 0 && bits as u32 & (1 << 30) != 0)
            || self.held_mods & flag != 0
            || self.held_key == vk
        {
            return RecordResult::Handled;
        }
        let repeated = self.presses[slot]
            .is_some_and(|(key, t)| key == vk && time.wrapping_sub(t) <= interval);
        if self.held_mods == 0 && self.held_key == 0 && !repeated {
            *self = Self::default();
        }
        self.presses[slot] = if repeated { None } else { Some((vk, time)) };
        self.held_mods |= flag;
        let draft = self.draft.get_or_insert(Shortcut {
            mods: 0,
            key: 0,
            tap: Tap::Single,
        });
        draft.mods |= flag;
        if flag == 0 {
            self.held_key = vk;
            draft.key = vk;
        }
        if repeated {
            draft.tap = match (draft.tap, flag) {
                (Tap::Modifier(_), 0) | (Tap::Main, 1..) => return RecordResult::MixedDouble,
                (_, 0) => Tap::Main,
                (Tap::Modifier(mask), f) => Tap::Modifier(mask | f),
                (_, f) => Tap::Modifier(f),
            };
        }
        RecordResult::Draft(*draft)
    }
}
#[derive(Clone, Copy)]
pub struct KeyTransition {
    pub vk: u16,
    pub down: bool,
    pub time: u32,
    pub interval: u32,
}
impl KeyTransition {
    pub fn read(handle: isize) -> Option<Self> {
        let mut packet = RAWINPUT::default();
        let mut bytes = size_of::<RAWINPUT>() as u32;
        unsafe {
            let read = GetRawInputData(
                handle as _,
                RID_INPUT,
                (&mut packet as *mut RAWINPUT).cast(),
                &mut bytes,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if read == u32::MAX || packet.header.dwType != RIM_TYPEKEYBOARD {
                return None;
            }
            let k = packet.data.keyboard;
            if k.VKey == 255 || k.MakeCode == 0xff {
                return None;
            }
            Some(Self {
                vk: physical_key(k.VKey, k.MakeCode, k.Flags),
                down: k.Flags & 1 == 0,
                time: windows_sys::Win32::UI::WindowsAndMessaging::GetMessageTime() as u32,
                interval: GetDoubleClickTime(),
            })
        }
    }
}
/// Raw input is authoritative as soon as the keyboard supplies a packet. Keep the
/// message path for input sources which deliver only legacy window messages.
#[derive(Default)]
pub struct EditorCapture {
    recorder: Recorder,
    raw: bool,
}
impl EditorCapture {
    pub fn uses_raw(&self) -> bool {
        self.raw
    }
    pub fn physical(&mut self, key: KeyTransition) -> RecordResult {
        if !self.raw {
            self.recorder = Recorder::default();
            self.raw = true;
        }
        self.recorder
            .key(key.vk, 0, key.down, key.time, key.interval)
    }
    pub fn message(
        &mut self,
        vk: u16,
        bits: isize,
        down: bool,
        time: u32,
        interval: u32,
    ) -> RecordResult {
        if !self.raw {
            return self.recorder.key(vk, bits, down, time, interval);
        }
        // Still let GPUI navigate/activate controls, and consume system Alt menu events.
        if matches!(vk, VK_ESCAPE | VK_TAB)
            || (self.recorder.navigating && matches!(vk, VK_SPACE | VK_RETURN))
        {
            RecordResult::Pass
        } else {
            RecordResult::Handled
        }
    }
}
impl Registration {
    pub fn trigger(&self, k: KeyTransition) -> bool {
        let Some((0, shortcut)) = self.active.get() else {
            return false;
        };
        self.gesture
            .borrow_mut()
            .transition(shortcut, k.vk, k.down, k.time, k.interval)
    }
    pub fn editor_input(&self, on: bool) -> Result<(), String> {
        if self.editing.get() != on && !self.current().is_some_and(Shortcut::enhanced) {
            raw_keyboard(self.hwnd, on)?;
        }
        self.editing.set(on);
        *self.gesture.borrow_mut() = Gesture::default();
        Ok(())
    }
}
#[derive(Default)]
struct Gesture {
    sides: u32,
    main_down: bool,
    // Eight physical modifier slots and one ordinary key. No text or event history is stored.
    first_press: [Option<u32>; 9],
    doubled: u32,
    fired: bool,
}
fn logical_modifiers(mut held: u32, requested: u32) -> u32 {
    for (flag, _, _, family) in SIDES {
        if requested & family != 0 && held & flag != 0 {
            held = (held & !flag) | family;
        }
    }
    held
}
impl Gesture {
    fn clear_taps(&mut self) {
        self.first_press = [None; 9];
        self.doubled = 0;
    }
    fn transition(&mut self, s: Shortcut, vk: u16, down: bool, now: u32, interval: u32) -> bool {
        const MAIN: u32 = 1 << 12;
        let (slot, bit, component) = if let Some((idx, &(flag, _, _, family))) =
            SIDES.iter().enumerate().find(|(_, (_, _, k, _))| *k == vk)
        {
            if (self.sides & flag != 0) == down {
                return false;
            } // Ignore key repeat.
            if down {
                self.sides |= flag
            } else {
                self.sides &= !flag
            }
            (
                idx,
                flag,
                Tap::Modifier(if s.mods & family != 0 { family } else { flag }),
            )
        } else if s.key != 0 && s.key == vk {
            if self.main_down == down {
                return false;
            }
            self.main_down = down;
            (8, MAIN, Tap::Main)
        } else {
            if down {
                self.clear_taps();
            }
            return false;
        };
        let held = logical_modifiers(self.sides, s.mods);
        let complete = held == s.mods && (s.key == 0 || self.main_down);
        if !complete {
            self.fired = false;
        }
        if !down {
            self.doubled &= !bit;
            return false;
        }
        if held & !s.mods != 0 {
            self.clear_taps();
            return false;
        }
        if s.tap.contains(component) {
            if self.first_press[slot].is_some_and(|t| now.wrapping_sub(t) <= interval) {
                self.first_press[slot] = None;
                self.doubled |= bit;
            } else {
                self.first_press[slot] = Some(now);
            }
        }
        let ready = match s.tap {
            Tap::Single => true,
            Tap::Main => self.doubled & MAIN != 0,
            Tap::Modifier(mask) => logical_modifiers(self.doubled, s.mods) & mask == mask,
        };
        if complete && !self.fired && ready {
            self.fired = true;
            self.clear_taps();
            true
        } else {
            false
        }
    }
}

// Both IDs belong to this window. Keep the old reservation until the new one is durable.
pub struct Registration {
    hwnd: HWND,
    active: Cell<Option<(i32, Shortcut)>>,
    gesture: RefCell<Gesture>,
    editing: Cell<bool>,
}
impl Registration {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            active: Cell::new(None),
            gesture: RefCell::default(),
            editing: Cell::new(false),
        }
    }
    pub fn current(&self) -> Option<Shortcut> {
        self.active.get().map(|(_, key)| key)
    }
    pub fn matches(&self, id: usize, data: isize) -> bool {
        self.active.get().is_some_and(|(n, s)| {
            n != 0 && id == n as usize && data as u32 == (u32::from(s.key) << 16 | s.mods)
        })
    }
    pub fn change(
        &self,
        shortcut: Shortcut,
        persist: impl FnOnce() -> io::Result<()>,
    ) -> Result<(), String> {
        shortcut.validate()?;
        let save = || persist().map_err(|e| format!("快捷键设置写入失败：{e}"));
        if self.current() == Some(shortcut) {
            return save();
        }
        let old = self.active.get();
        let id = if old.is_some_and(|(id, _)| id == 1) {
            2
        } else {
            1
        };
        let raw_before = old.is_some_and(|(id, _)| id == 0);
        let raw_after = shortcut.enhanced();
        if raw_after && !raw_before && !self.editing.get() {
            raw_keyboard(self.hwnd, true)?;
        }
        if !raw_after
            && unsafe {
                RegisterHotKey(
                    self.hwnd,
                    id,
                    shortcut.mods | MOD_NOREPEAT,
                    shortcut.key.into(),
                )
            } == 0
        {
            return Err(format!("{shortcut} 已被占用或由系统保留，请换一个组合。"));
        }
        if let Err(e) = save() {
            if raw_after {
                if !raw_before && !self.editing.get() {
                    let _ = raw_keyboard(self.hwnd, false);
                }
            } else {
                unsafe { UnregisterHotKey(self.hwnd, id) };
            }
            return Err(e);
        }
        if let Some((old_id, _)) = old {
            if old_id != 0 {
                unsafe { UnregisterHotKey(self.hwnd, old_id) };
            } else if !raw_after && !self.editing.get() {
                let _ = raw_keyboard(self.hwnd, false);
            }
        }
        *self.gesture.borrow_mut() = Gesture::default();
        self.active
            .set(Some((if raw_after { 0 } else { id }, shortcut)));
        Ok(())
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        if self.editing.get() || self.current().is_some_and(Shortcut::enhanced) {
            let _ = raw_keyboard(self.hwnd, false);
        }
        if let Some((id, _)) = self.active.get() {
            if id != 0 {
                unsafe { UnregisterHotKey(self.hwnd, id) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    static RAW_REGISTRATION_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[test]
    fn opposite_alts_have_independent_down_state() {
        for (a, b) in [(0x00380001, 0x61380001), (0x01380001, 0x60380001)] {
            let mut editor = EditorCapture::default();
            editor.message(VK_MENU, a, true, 0, 500);
            assert!(
                matches!(editor.message(VK_MENU,b,true,25,500),RecordResult::Draft(s) if s.to_string()=="LAlt+RAlt")
            );
            assert!(matches!(
                editor.message(VK_MENU, b, true, 50, 500),
                RecordResult::Handled
            ));
        }
    }
    #[test]
    fn system_alt_pair_survives_legacy_and_raw_input_interleaving() {
        for (left_bits, right_bits) in [
            (0x0038_0001isize, 0x6138_0001isize),
            (0x6138_0001isize, 0x0038_0001isize),
        ] {
            let mut c = EditorCapture::default();
            c.message(VK_MENU, left_bits, true, 0, 500); // Left Alt WM_SYSKEYDOWN.
            c.physical(KeyTransition {
                vk: VK_LMENU,
                down: true,
                time: 1,
                interval: 500,
            });
            c.message(VK_MENU, right_bits, true, 25, 500); // Right Alt WM_SYSKEYDOWN is delivered with ALT context.
            assert!(
                matches!(c.physical(KeyTransition{vk:VK_RMENU,down:true,time:26,interval:500}),RecordResult::Draft(s) if s.to_string()=="LAlt+RAlt")
            );
            assert!(matches!(
                c.physical(KeyTransition {
                    vk: VK_RMENU,
                    down: false,
                    time: 40,
                    interval: 500
                }),
                RecordResult::Handled
            ));
            assert!(matches!(
                c.physical(KeyTransition {
                    vk: VK_LMENU,
                    down: false,
                    time: 50,
                    interval: 500
                }),
                RecordResult::Handled
            ));
        }
    }
    #[test]
    fn real_windows_sink_input_records_opposite_alts_in_both_orders() {
        let _lock = RAW_REGISTRATION_TEST_LOCK.lock().unwrap();
        use std::{
            mem::size_of,
            time::{Duration, Instant},
        };
        use windows_sys::Win32::{
            UI::WindowsAndMessaging::HWND_MESSAGE,
            UI::{
                Input::KeyboardAndMouse::*,
                Input::{RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices},
                WindowsAndMessaging::*,
            },
        };
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                windows_sys::core::w!(""),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let device = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 6,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            };
            assert_ne!(
                RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32),
                0
            );
            for (first_extended, second_extended) in [(false, true), (true, false)] {
                let mut editor = EditorCapture::default();
                let step = |extended: bool, up: bool| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: 0,
                            wScan: 0x38,
                            dwFlags: KEYEVENTF_SCANCODE
                                | (if extended { KEYEVENTF_EXTENDEDKEY } else { 0 })
                                | (if up { KEYEVENTF_KEYUP } else { 0 }),
                            ..Default::default()
                        },
                    },
                };
                let events = [
                    step(first_extended, false),
                    step(second_extended, false),
                    step(second_extended, true),
                    step(first_extended, true),
                ];
                assert_eq!(SendInput(4, events.as_ptr(), size_of::<INPUT>() as i32), 4);
                let until = Instant::now() + Duration::from_secs(2);
                let mut captured = 0;
                let mut final_chord = None;
                while captured < 4 && Instant::now() < until {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, hwnd, WM_INPUT, WM_INPUT, PM_REMOVE) != 0 {
                        assert_eq!(
                            msg.wParam as u32, RIM_INPUTSINK,
                            "test must exercise background raw input"
                        );
                        if let Some(key) = KeyTransition::read(msg.lParam) {
                            if let RecordResult::Draft(chord) = editor.physical(key) {
                                final_chord = Some(chord);
                            }
                        }
                        DefWindowProcW(msg.hwnd, msg.message, msg.wParam, msg.lParam);
                        captured += 1;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                assert_eq!(captured, 4, "raw input sink packets arrived");
                assert_eq!(final_chord.unwrap().to_string(), "LAlt+RAlt");
            }
            RegisterRawInputDevices(
                &RAWINPUTDEVICE {
                    usUsagePage: 1,
                    usUsage: 6,
                    dwFlags: RIDEV_REMOVE,
                    hwndTarget: std::ptr::null_mut(),
                },
                1,
                size_of::<RAWINPUTDEVICE>() as u32,
            );
            DestroyWindow(hwnd);
        }
    }
    #[test]
    fn physical_editor_ignores_duplicate_legacy_transitions() {
        for (first, second) in [(VK_LMENU, VK_RMENU), (VK_RMENU, VK_LMENU)] {
            let mut editor = EditorCapture::default();
            let key = |vk, down, time| KeyTransition {
                vk,
                down,
                time,
                interval: 500,
            };
            editor.physical(key(first, true, 0));
            editor.message(VK_MENU, 0x00380001, true, 1, 500);
            assert!(
                matches!(editor.physical(key(second,true,30)),RecordResult::Draft(s) if s.to_string()=="LAlt+RAlt")
            );
            editor.message(VK_MENU, 0x61380001, true, 31, 500);
            assert!(matches!(
                editor.physical(key(second, false, 60)),
                RecordResult::Handled
            ));
            assert!(matches!(
                editor.physical(key(first, false, 80)),
                RecordResult::Handled
            ));
        }
    }
    #[test]
    fn recorder_distinguishes_double_press_from_hold_and_timeout() {
        let mut r = Recorder::default();
        let press = |r: &mut Recorder, down, time, repeat| {
            r.key(75, if repeat { 1 << 30 } else { 0 }, down, time, 500)
        };
        assert!(matches!(press(&mut r,true,5,false),RecordResult::Draft(k) if k.tap==Tap::Single));
        assert!(matches!(
            press(&mut r, true, 50, true),
            RecordResult::Handled
        ));
        press(&mut r, false, 65, false);
        assert!(
            matches!(press(&mut r,true,150,false),RecordResult::Draft(k) if k.to_string()=="K+K")
        );
        press(&mut r, false, 170, false);
        assert!(
            matches!(press(&mut r,true,900,false),RecordResult::Draft(k) if k.tap==Tap::Single)
        );
        press(&mut r, false, 915, false);
        assert!(
            matches!(press(&mut r,true,1500,false),RecordResult::Draft(k) if k.tap==Tap::Single)
        );
    }
    #[test]
    fn recorder_rejects_simultaneous_double_modifier_and_double_main() {
        let mut r = Recorder::default();
        let right = 1 << 24;
        r.key(VK_MENU, right, true, 0, 500);
        r.key(VK_MENU, right, false, 10, 500);
        assert!(
            matches!(r.key(VK_MENU,right,true,20,500),RecordResult::Draft(k) if k.to_string()=="RAlt+RAlt")
        );
        r.key(75, 0, true, 30, 500);
        r.key(75, 0, false, 40, 500);
        assert!(matches!(
            r.key(75, 0, true, 50, 500),
            RecordResult::MixedDouble
        ));
    }
    fn run_keys(spec: &str, events: &[(u16, bool, u32)]) -> usize {
        let shortcut = spec.parse().unwrap();
        let mut g = Gesture::default();
        events
            .iter()
            .filter(|&&(k, down, t)| g.transition(shortcut, k, down, t, 500))
            .count()
    }
    #[test]
    fn advanced_settings_roundtrip_and_validation() {
        for (legacy, display) in [
            ("W×2", "W+W"),
            ("LAlt + W×2", "LAlt+W+W"),
            ("RAlt×2", "RAlt+RAlt"),
        ] {
            let shortcut = legacy.parse::<Shortcut>().unwrap();
            assert_eq!(shortcut.to_string(), display);
            assert_eq!(display.parse(), Ok(shortcut));
        }
        for spec in [
            "LAlt+RAlt",
            "lalt×2",
            "RShift+A×2",
            "Ctrl×2+K",
            "LWin + RWin×2",
            "F8×2",
            "A×2",
        ] {
            let s = spec.parse::<Shortcut>().unwrap();
            assert_eq!(s.to_string().parse(), Ok(s));
        }
        for spec in [
            "LAlt×2 + K×2",
            "Alt + LAlt",
            "LAlt+LAlt+LAlt",
            "LAlt+LAlt+W+W",
            "K+F9",
        ] {
            assert!(spec.parse::<Shortcut>().is_err(), "{spec}")
        }
    }
    #[test]
    fn double_both_modifiers() {
        let spec = "LAlt+LAlt+RAlt+RAlt";
        assert_eq!(spec.parse::<Shortcut>().unwrap().to_string(), spec);
        assert!(format!("{spec} + K×2").parse::<Shortcut>().is_err());
        assert_eq!(
            run_keys(
                spec,
                &[
                    (VK_LMENU, true, 0),
                    (VK_RMENU, true, 10),
                    (VK_LMENU, false, 20),
                    (VK_RMENU, false, 30),
                    (VK_LMENU, true, 50),
                    (VK_RMENU, true, 60)
                ]
            ),
            1
        );
    }
    #[test]
    fn both_alt_keys_and_side_specific_combinations() {
        assert_eq!(physical_key(VK_MENU, 0x38, 2), VK_RMENU);
        assert_eq!(physical_key(VK_MENU, 0x38, 0), VK_LMENU);
        assert_eq!(physical_key(VK_SHIFT, 0x36, 1), VK_RSHIFT);
        assert_eq!(physical_key(VK_CONTROL, 0x1d, 2), VK_RCONTROL);
        for (first, second) in [(VK_LMENU, VK_RMENU), (VK_RMENU, VK_LMENU)] {
            assert_eq!(
                run_keys(
                    "LAlt+RAlt",
                    &[
                        (first, true, 0),
                        (first, true, 5),
                        (second, true, 10),
                        (second, true, 11),
                        (second, false, 15),
                        (second, true, 20)
                    ]
                ),
                2
            );
        }
        assert_eq!(
            run_keys("RShift+K", &[(VK_LSHIFT, true, 0), (75, true, 5)]),
            0
        );
        assert_eq!(
            run_keys("RShift+K", &[(VK_RSHIFT, true, 0), (75, true, 5)]),
            1
        );
    }
    #[test]
    fn double_tap_needs_release_and_respects_timeout() {
        let k = VK_LMENU;
        let single = [(k, true, 0), (k, true, 50), (k, false, 70)];
        assert_eq!(run_keys("LAlt×2", &single), 0);
        for (delay, count) in [(300, 1), (501, 0)] {
            assert_eq!(
                run_keys("LAlt×2", &[(k, true, 0), (k, false, 70), (k, true, delay)]),
                count
            );
        }
        assert_eq!(
            run_keys(
                "Alt×2",
                &[(k, true, 0), (k, false, 20), (VK_RMENU, true, 100)]
            ),
            0
        );
        assert_eq!(
            run_keys(
                "LAlt×2",
                &[
                    (k, true, 0),
                    (k, false, 30),
                    (65, true, 40),
                    (65, false, 51),
                    (k, true, 60)
                ]
            ),
            0
        );
        assert_eq!(
            run_keys(
                "LAlt×2",
                &[
                    (k, true, 0),
                    (k, false, 20),
                    (k, true, 40),
                    (k, false, 60),
                    (k, true, 80),
                    (k, false, 100),
                    (k, true, 120)
                ]
            ),
            2
        );
    }
    #[test]
    fn only_marked_key_needs_two_presses() {
        assert_eq!(
            run_keys(
                "LAlt+RAlt×2",
                &[
                    (VK_LMENU, true, 0),
                    (VK_RMENU, true, 20),
                    (VK_RMENU, false, 40),
                    (VK_RMENU, true, 60)
                ]
            ),
            1
        );
        assert_eq!(
            run_keys(
                "RCtrl+K×2",
                &[
                    (VK_RCONTROL, true, 0),
                    (75, true, 10),
                    (75, false, 20),
                    (75, true, 40),
                    (75, true, 80)
                ]
            ),
            1
        );
        assert_eq!(
            run_keys(
                "RCtrl×2+K",
                &[
                    (VK_RCONTROL, true, 0),
                    (VK_RCONTROL, false, 20),
                    (VK_RCONTROL, true, 40),
                    (75, true, 50)
                ]
            ),
            1
        );
        assert_eq!(
            run_keys(
                "RCtrl×2+K",
                &[
                    (75, true, 0),
                    (VK_RCONTROL, true, 10),
                    (VK_RCONTROL, false, 20),
                    (VK_RCONTROL, true, 40)
                ]
            ),
            1
        );
    }
    #[test]
    fn windows_raw_input_can_switch_back_to_registered_hotkey() {
        let _lock = RAW_REGISTRATION_TEST_LOCK.lock().unwrap();
        use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};
        unsafe {
            let h = CreateWindowExW(
                0,
                w!("STATIC"),
                w!(""),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!h.is_null());
            let r = Registration::new(h);
            let advanced = "LAlt+RAlt×2".parse().unwrap();
            r.change(advanced, || Ok(())).unwrap();
            assert_eq!(r.current(), Some(advanced));
            let regular = "Ctrl+Shift+F23".parse().unwrap();
            assert!(
                r.change(regular, || Err(io::Error::other("write failed")))
                    .is_err()
            );
            assert_eq!(r.current(), Some(advanced));
            r.change(regular, || Ok(())).unwrap();
            assert_eq!(r.current(), Some(regular));
            drop(r);
            DestroyWindow(h);
        }
    }
    #[test]
    fn settings_roundtrip() {
        for spec in [
            "Ctrl+Alt+K",
            "Shift + Win + Space",
            "F8",
            "Ctrl+1",
            "Ctrl + Down",
        ] {
            let s = spec.parse::<Shortcut>().unwrap();
            assert_eq!(s.to_string().parse(), Ok(s));
        }
        for spec in ["A", "Ctrl+Ctrl+Ctrl+G", "F12", "Ctrl+Unknown", ""] {
            assert!(spec.parse::<Shortcut>().is_err());
        }
    }
    #[test]
    fn transactional_windows_registration() {
        let _lock = RAW_REGISTRATION_TEST_LOCK.lock().unwrap();
        let r = Registration::new(std::ptr::null_mut());
        let key = |k| Shortcut {
            mods: MOD_ALT | MOD_CONTROL | MOD_SHIFT,
            key: k,
            tap: Tap::Single,
        };
        let first = key(VK_F21);
        let second = key(VK_F22);
        r.change(first, || Ok(())).unwrap();
        assert!(unsafe { RegisterHotKey(r.hwnd, 90, second.mods, second.key.into()) } != 0);
        assert!(
            r.change(second, || panic!("cannot save occupied chord"))
                .is_err()
        );
        unsafe { UnregisterHotKey(r.hwnd, 90) };
        assert_eq!(r.current(), Some(first));
        assert!(
            r.change(second, || Err(io::Error::other("read-only")))
                .is_err()
        );
        assert_eq!(r.current(), Some(first));
        r.change(second, || Ok(())).unwrap();
        assert!(r.matches(2, ((u32::from(second.key) << 16) | second.mods) as isize));
        assert!(unsafe { RegisterHotKey(r.hwnd, 90, first.mods, first.key.into()) } != 0);
        unsafe { UnregisterHotKey(r.hwnd, 90) };
    }
}
