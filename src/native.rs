use crate::hotkeys::{DEFAULT, FALLBACK, Registration, Shortcut};
use crate::hotkeys::{EditorCapture, KeyTransition, RecordResult};

use std::cell::RefCell;
use std::{
    ffi::{OsStr, OsString},
    io,
    mem::size_of,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Globalization::*,
        Storage::FileSystem::GetShortPathNameW,
        System::{
            Threading::{CreateMutexW, GetCurrentProcessId},
            WindowsProgramming::*,
        },
        UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

pub fn set_taskbar_identity() -> Result<(), String> {
    // Must match the installer shortcut; set before GPUI creates any HWND.
    let hr = unsafe { SetCurrentProcessExplicitAppUserModelID(w!("Tinglu.Desktop")) };
    if hr < 0 {
        Err(format!("任务栏标识设置失败：0x{hr:08X}"))
    } else {
        Ok(())
    }
}
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}
fn fill(dst: &mut [u16], s: &str) {
    let len = dst.len().saturating_sub(1);
    for (d, c) in dst.iter_mut().take(len).zip(s.encode_utf16()) {
        *d = c;
    }
}
pub fn short_path(p: &Path) -> PathBuf {
    let src = wide(p);
    let mut out = vec![0; 32768];
    let n = unsafe { GetShortPathNameW(src.as_ptr(), out.as_mut_ptr(), out.len() as u32) } as usize;
    if n > 0 && n < out.len() {
        OsString::from_wide(&out[..n]).into()
    } else {
        p.into()
    }
}
pub fn settings_file() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Tinglu/settings.ini")
}
const STARTUP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_VALUE: &str = "Tinglu.Desktop";
pub const STARTUP_ARG: &str = "--autostart";

fn startup_command() -> io::Result<String> {
    Ok(format!(
        "\"{}\" {STARTUP_ARG}",
        std::env::current_exe()?.display()
    ))
}

pub fn startup_enabled() -> bool {
    windows_registry::CURRENT_USER
        .open(STARTUP_KEY)
        .and_then(|key| key.get_string(STARTUP_VALUE))
        .ok()
        .zip(startup_command().ok())
        .is_some_and(|(registered, expected)| registered.eq_ignore_ascii_case(&expected))
}

pub fn set_startup(enabled: bool) -> io::Result<()> {
    if enabled {
        let command = startup_command()?;
        let key = windows_registry::CURRENT_USER
            .create(STARTUP_KEY)
            .map_err(io::Error::other)?;
        key.set_string(STARTUP_VALUE, command)
            .map_err(io::Error::other)
    } else if startup_enabled() {
        let key = windows_registry::CURRENT_USER
            .options()
            .write()
            .open(STARTUP_KEY)
            .map_err(io::Error::other)?;
        key.remove_value(STARTUP_VALUE).map_err(io::Error::other)
    } else {
        Ok(())
    }
}
pub fn setting(key: &str) -> OsString {
    let mut buf = vec![0; 32768];
    let n = unsafe {
        GetPrivateProfileStringW(
            w!("voice"),
            wide(key).as_ptr(),
            w!(""),
            buf.as_mut_ptr(),
            buf.len() as u32,
            wide(settings_file()).as_ptr(),
        )
    };
    OsString::from_wide(&buf[..n as usize])
}
pub fn save_setting(key: &str, v: &OsStr) -> io::Result<()> {
    let file = settings_file();
    std::fs::create_dir_all(file.parent().unwrap())?;
    // The Windows profile APIs preserve Unicode paths in UTF-16 INI files.
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
    {
        Ok(mut ini) => {
            use std::io::Write;
            ini.write_all(&[0xff, 0xfe])?;
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    if unsafe {
        WritePrivateProfileStringW(
            w!("voice"),
            wide(key).as_ptr(),
            wide(v).as_ptr(),
            wide(file).as_ptr(),
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub fn pick_model(hwnd: HWND) -> Option<PathBuf> {
    let mut buf = vec![0; 32768];
    let mut dlg = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrTitle: w!("选择 Whisper 模型"),
        lpstrFilter: w!("Whisper 模型 (*.bin)\0*.bin\0"),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dlg) } != 0 {
        Some(OsString::from_wide(&buf[..buf.iter().position(|&v| v == 0)?]).into())
    } else {
        None
    }
}
#[derive(Clone, Copy, PartialEq)]
pub struct Target {
    pub window: HWND,
    control: HWND,
}
impl Target {
    pub fn is_current(self) -> bool {
        !self.control.is_null() && Self::current() == self
    }

    pub fn modifiers_down() -> bool {
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            .any(|key| unsafe { GetAsyncKeyState(*key as i32) < 0 })
    }

    pub fn current() -> Self {
        unsafe {
            let window = GetForegroundWindow();
            let thread = GetWindowThreadProcessId(window, null_mut());
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(thread, &mut info);
            Self {
                window,
                control: info.hwndFocus,
            }
        }
    }
    pub fn insert(self, text: &str) -> bool {
        let units: Vec<_> = text.encode_utf16().collect();
        if units.is_empty() || units.len() > 4096 || self.control.is_null() {
            return false;
        }
        let mut inputs = Vec::with_capacity(units.len() * 2);
        for unit in units {
            for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wScan: unit,
                            dwFlags: flags,
                            ..Default::default()
                        },
                    },
                })
            }
        }
        unsafe {
            if Self::modifiers_down() || !self.is_current() {
                return false;
            }
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            ) == inputs.len() as u32
        }
    }
}
pub fn simplified(s: String) -> String {
    let input: Vec<_> = s.encode_utf16().collect();
    let mut out = vec![0; input.len() * 2 + 1];
    let n = unsafe {
        LCMapStringEx(
            w!("zh-CN"),
            LCMAP_SIMPLIFIED_CHINESE,
            input.as_ptr(),
            input.len() as i32,
            out.as_mut_ptr(),
            out.len() as i32,
            null(),
            null(),
            0,
        )
    };
    if n > 0 {
        String::from_utf16_lossy(&out[..n as usize])
    } else {
        s
    }
}

pub const ICON_ID: u32 = 1;
pub const TRAY: u32 = WM_APP + 1;
const TIMER: usize = 0x7130;
fn window_property() -> Vec<u16> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    std::env::current_exe().unwrap_or_default().hash(&mut hash);
    wide(format!("Tinglu.Rust.Window.{:016x}", hash.finish()))
}
#[derive(Clone, Copy)]
pub enum Event {
    TrayMenu(POINT),
    Show,
    Recorded(Shortcut),
    InvalidRecording,
    Toggle(Target),
    Tick,
    Cancel,
    Exit,
}
pub struct Instance(HANDLE);
impl Instance {
    pub fn acquire(reopen_existing: bool) -> io::Result<Option<Self>> {
        unsafe {
            let prop = window_property();
            let h = CreateMutexW(null(), 0, prop.as_ptr());
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                if reopen_existing {
                    EnumWindows(Some(reopen), prop.as_ptr() as LPARAM);
                }
                return Ok(None);
            }
            Ok(Some(Self(h)))
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
unsafe extern "system" fn reopen(h: HWND, property: LPARAM) -> i32 {
    unsafe {
        if !GetPropW(h, property as _).is_null() {
            show(h);
            return 0;
        }
        1
    }
}
fn show(h: HWND) {
    unsafe {
        ShowWindow(
            h,
            if IsIconic(h) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(h);
    }
}

struct Bridge {
    tx: async_channel::Sender<Event>,
    icon: HICON,
    taskbar: u32,
    hotkeys: Registration,
    recorder: RefCell<Option<EditorCapture>>,
}
fn icon_data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        hIcon: icon,
        uCallbackMessage: TRAY,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        ..Default::default()
    };
    fill(&mut d.szTip, "Voice");
    d
}
unsafe extern "system" fn callback(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    unsafe {
        let b = &*(data as *const Bridge);
        match m {
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let result = b.recorder.borrow_mut().as_mut().map(|r| {
                    r.message(
                        w as u16,
                        l,
                        m == WM_KEYDOWN || m == WM_SYSKEYDOWN,
                        GetMessageTime() as u32,
                        GetDoubleClickTime(),
                    )
                });
                match result {
                    Some(RecordResult::Draft(chord)) => {
                        let _ = b.tx.try_send(Event::Recorded(chord));
                        0
                    }
                    Some(RecordResult::MixedDouble) => {
                        let _ = b.tx.try_send(Event::InvalidRecording);
                        0
                    }
                    Some(RecordResult::Handled) => 0,
                    _ => DefSubclassProc(h, m, w, l),
                }
            }
            WM_KILLFOCUS | WM_LBUTTONDOWN => {
                if let Some(r) = b.recorder.borrow_mut().as_mut() {
                    *r = EditorCapture::default();
                }
                DefSubclassProc(h, m, w, l)
            }
            WM_CLOSE => {
                ShowWindow(h, SW_HIDE);
                0
            }
            WM_INPUT => {
                if let Some(key) = KeyTransition::read(l) {
                    let mut editor = b.recorder.borrow_mut();
                    // The raw-input sink flag indicates how Windows delivered this packet,
                    // not which key went down. A focused editor must consume both RIM_INPUT
                    // and RIM_INPUTSINK; filtering on wParam loses the second system Alt.
                    let mut foreground_pid = 0;
                    GetWindowThreadProcessId(GetForegroundWindow(), &mut foreground_pid);
                    let capturing = is_focused_recording_input(
                        w,
                        editor.is_some(),
                        foreground_pid == GetCurrentProcessId(),
                    );
                    if let Some(capture) = editor.as_mut().filter(|_| capturing) {
                        match capture.physical(key) {
                            RecordResult::Draft(chord) => {
                                let _ = b.tx.try_send(Event::Recorded(chord));
                            }
                            RecordResult::MixedDouble => {
                                let _ = b.tx.try_send(Event::InvalidRecording);
                            }
                            _ => (),
                        }
                    } else if !capturing && b.hotkeys.trigger(key) {
                        let _ = b.tx.try_send(Event::Toggle(Target::current()));
                    }
                }
                DefSubclassProc(h, m, w, l)
            }
            WM_HOTKEY if b.hotkeys.matches(w, l) => {
                if b.recorder.borrow().as_ref().is_some_and(|r| r.uses_raw())
                    && GetForegroundWindow() == h
                {
                    return 0;
                }
                let _ = b.tx.try_send(Event::Toggle(Target::current()));
                0
            }
            WM_TIMER if w == TIMER => {
                let _ = b.tx.try_send(Event::Tick);
                0
            }
            WM_COMMAND if l == 0 && (1..=3).contains(&w) => {
                match w {
                    1 => show(h),
                    2 => {
                        let _ = b.tx.try_send(Event::Cancel);
                    }
                    _ => {
                        let _ = b.tx.try_send(Event::Exit);
                    }
                }
                0
            }
            TRAY => {
                match l as u32 {
                    WM_LBUTTONUP => show(h),
                    WM_RBUTTONUP => {
                        let mut point = POINT::default();
                        if GetCursorPos(&mut point) != 0 {
                            let _ = b.tx.try_send(Event::TrayMenu(point));
                        }
                    }
                    _ => (),
                }
                0
            }
            _ if m == b.taskbar => {
                Shell_NotifyIconW(NIM_ADD, &icon_data(h, b.icon));
                0
            }
            _ => DefSubclassProc(h, m, w, l),
        }
    }
}

pub struct Desktop {
    pub hwnd: HWND,
    bridge: Box<Bridge>,
    pub preferred: Shortcut,
}
impl Desktop {
    pub fn attach(hwnd: HWND, tx: async_channel::Sender<Event>) -> io::Result<Self> {
        unsafe {
            let icon = LoadImageW(
                windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null()),
                1usize as _,
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE,
            ) as HICON;
            if icon.is_null() {
                return Err(io::Error::last_os_error());
            }
            let bridge = Box::new(Bridge {
                tx,
                icon,
                hotkeys: Registration::new(hwnd),
                recorder: RefCell::new(None),
                taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
            });
            if SetWindowSubclass(
                hwnd,
                Some(callback),
                1,
                (&*bridge as *const Bridge) as usize,
            ) == 0
            {
                DestroyIcon(icon);
                return Err(io::Error::last_os_error());
            }
            let desktop = Self {
                hwnd,
                bridge,
                preferred: setting("hotkey")
                    .to_string_lossy()
                    .parse()
                    .unwrap_or(DEFAULT),
            };
            if Shell_NotifyIconW(NIM_ADD, &icon_data(hwnd, icon)) == 0 {
                return Err(io::Error::other("无法创建通知区域图标"));
            }
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
            SetPropW(hwnd, window_property().as_ptr(), 1usize as HANDLE);
            if desktop
                .bridge
                .hotkeys
                .change(desktop.preferred, || Ok(()))
                .is_err()
                && desktop.preferred == DEFAULT
            {
                let _ = desktop.bridge.hotkeys.change(FALLBACK, || Ok(()));
            }

            Ok(desktop)
        }
    }
    pub fn recording_shortcut(&self, on: bool) {
        // Legacy input remains available if raw keyboard registration is unavailable.
        let _ = self.bridge.hotkeys.editor_input(on);
        *self.bridge.recorder.borrow_mut() = on.then(EditorCapture::default);
    }
    pub fn current_hotkey(&self) -> Option<Shortcut> {
        self.bridge.hotkeys.current()
    }
    pub fn set_hotkey(&mut self, key: Shortcut) -> Result<(), String> {
        self.bridge
            .hotkeys
            .change(key, || save_setting("hotkey", OsStr::new(&key.to_string())))?;
        self.preferred = key;
        Ok(())
    }
    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
    pub fn show(&self) {
        show(self.hwnd);
    }
    pub fn sender(&self) -> async_channel::Sender<Event> {
        self.bridge.tx.clone()
    }
    pub fn tick_every(&self, milliseconds: Option<u32>) {
        unsafe {
            if let Some(milliseconds) = milliseconds {
                SetTimer(self.hwnd, TIMER, milliseconds, None);
            } else {
                KillTimer(self.hwnd, TIMER);
            }
        }
    }
    pub fn notify(&self, text: &str) {
        let mut d = icon_data(self.hwnd, self.bridge.icon);
        d.uFlags = NIF_INFO;
        fill(&mut d.szInfoTitle, "Voice");
        fill(&mut d.szInfo, text);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe {
            self.tick_every(None);
            RemoveWindowSubclass(self.hwnd, Some(callback), 1);
            RemovePropW(self.hwnd, window_property().as_ptr());
            Shell_NotifyIconW(NIM_DELETE, &icon_data(self.hwnd, self.bridge.icon));
            DestroyIcon(self.bridge.icon);
        }
    }
}
pub fn failure(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            w!("Voice"),
            MB_ICONERROR | MB_OK,
        );
    }
}
fn is_focused_recording_input(
    _delivery_mode: WPARAM,
    capture_armed: bool,
    foreground_is_app: bool,
) -> bool {
    capture_armed && foreground_is_app
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_foreground_raw_input_delivery_modes_reach_editor_capture() {
        assert!(is_focused_recording_input(0, true, true));
        assert!(is_focused_recording_input(1, true, true));
        assert!(!is_focused_recording_input(1, true, false));
        assert!(!is_focused_recording_input(1, false, true));
    }
    #[test]
    fn simplified_dictation_preserves_punctuation() {
        assert_eq!(super::simplified("這是語音輸入。".into()), "这是语音输入。");
    }
}
