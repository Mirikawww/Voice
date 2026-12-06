use crate::waveform::Waveform;
use gpui::{prelude::*, *};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{f32::consts::TAU, mem::size_of, time::Duration};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

const WIDTH: i32 = 188;
const HEIGHT: i32 = 46;
pub const PROCESSING_CAPTION: &str = "处理中";
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Recording(u64, Waveform),
    Decoding,
}
impl Phase {
    fn caption(self) -> String {
        match self {
            Self::Recording(s, _) => format!("正在录音　{:02}:{:02}", s / 60, s % 60),
            Self::Decoding => PROCESSING_CAPTION.into(),
        }
    }
    fn seconds(self) -> Option<u64> {
        match self {
            Self::Recording(seconds, _) => Some(seconds),
            Self::Decoding => None,
        }
    }
}

fn processing_arc(turn: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let radius = 6.5;
            let radii = point(px(radius), px(radius));
            let at = |angle: f32| {
                let (sin, cos) = angle.sin_cos();
                bounds.center() + point(px(cos * radius), px(sin * radius))
            };
            let angle = (turn - 0.25) * TAU;
            let mut arc = PathBuilder::stroke(px(1.75));
            arc.move_to(at(angle));
            arc.arc_to(radii, px(0.), true, true, at(angle + TAU * 0.72));
            if let Ok(path) = arc.build() {
                window.paint_path(path, rgb(0xf4f4f4));
            }
        },
    )
    .size(px(16.))
}

fn animations_enabled() -> bool {
    let mut enabled: windows_sys::core::BOOL = 1;
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    read == 0 || enabled != 0
}

fn processing_indicator(animate: bool) -> AnyElement {
    if animate {
        // A repeating GPUI animation requests frames only while this element is present.
        div()
            .with_animation(
                "processing-indicator",
                Animation::new(Duration::from_millis(900)).repeat(),
                |element, turn| element.child(processing_arc(turn)),
            )
            .into_any_element()
    } else {
        processing_arc(0.).into_any_element()
    }
}

struct Capsule {
    phase: Phase,
    animate: bool,
}
impl Render for Capsule {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let wave = match self.phase {
            Phase::Recording(_, wave) => Some(wave),
            Phase::Decoding => None,
        };
        let mark = div()
            .flex()
            .items_center()
            .justify_center()
            .w(px(23.))
            .when_some(wave, |d, wave| {
                d.gap(px(1.5)).children(wave.0.map(|bar| {
                    div()
                        .w(px(2.))
                        .h(px(2. + f32::from(bar)))
                        .rounded_full()
                        .bg(rgb(0xf4f4f4))
                }))
            })
            .when(wave.is_none(), |d| {
                d.child(processing_indicator(self.animate))
            });
        div()
            .size_full()
            .rounded_full()
            .bg(rgb(0x303030))
            .flex()
            .items_center()
            .px(px(15.))
            .gap(px(9.))
            .text_color(rgb(0xf7f7f7))
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .child(mark)
            .child(if wave.is_some() {
                "录音中"
            } else {
                PROCESSING_CAPTION
            })
            .when_some(self.phase.seconds(), |d, s| {
                d.child(div().flex_1())
                    .child(div().w(px(1.)).h(px(15.)).bg(rgb(0x606060)))
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(15.))
                            .text_color(rgb(0xdddddd))
                            .child(format!("{:02}:{:02}", s / 60, s % 60)),
                    )
            })
    }
}

pub(crate) fn hwnd(window: &Window) -> HWND {
    match HasWindowHandle::window_handle(window)
        .expect("GPUI Windows handle")
        .as_raw()
    {
        RawWindowHandle::Win32(h) => h.hwnd.get() as HWND,
        _ => unreachable!(),
    }
}
// Win32 is used for desktop placement and input policy only. GPUI owns all pixels.
unsafe extern "system" fn frameless_popup(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    passive: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCCALCSIZE => 0,
            WM_NCHITTEST if passive != 0 => HTTRANSPARENT as _,
            WM_MOUSEACTIVATE if passive != 0 => MA_NOACTIVATE as _,
            _ => DefSubclassProc(hwnd, msg, wp, lp),
        }
    }
}
pub(crate) fn popup_options(width: i32, height: i32) -> WindowOptions {
    WindowOptions {
        kind: WindowKind::PopUp,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width as f32), px(height as f32)),
        ))),
        titlebar: None,
        show: false,
        focus: false,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

pub(crate) fn show_popup<V: Render>(
    handle: WindowHandle<V>,
    anchor: Option<POINT>,
    width: i32,
    height: i32,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let Ok(h) = handle.update(cx, |_, window, _| hwnd(window)) else {
            return;
        };
        // SetWindowPos sends WM_SIZE synchronously. Run it outside a GPUI
        // update so the resize callback can update the viewport.
        place_popup(h, anchor, width, height);
        unsafe { InvalidateRect(h, std::ptr::null(), 0) };
    })
    .detach();
}

fn place_popup(h: HWND, anchor: Option<POINT>, width: i32, height: i32) {
    let passive = anchor.is_none();
    unsafe {
        SetWindowSubclass(h, Some(frameless_popup), 1, usize::from(passive));
        let monitor = anchor.map_or_else(
            || MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST),
            |p| MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST),
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let (mut dpi, mut y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
        let scale = |v: i32| (v * dpi.max(96) as i32 + 48) / 96;
        let r = info.rcWork;
        let (w, hg) = (scale(width), scale(height));
        let (x, y) = match anchor {
            Some(p) => (
                p.x.min(r.right - w).max(r.left),
                (p.y - hg).min(r.bottom - hg).max(r.top),
            ),
            None => ((r.left + r.right - w) / 2, r.bottom - hg - scale(24)),
        };
        SetWindowLongPtrW(
            h,
            GWL_STYLE,
            (WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS) as isize,
        );
        let mut style =
            (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW;
        if passive {
            style |= WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, style as isize);

        SetWindowPos(
            h,
            HWND_TOPMOST,
            x,
            y,
            w,
            hg,
            SWP_FRAMECHANGED | SWP_SHOWWINDOW | if passive { SWP_NOACTIVATE } else { 0 },
        );
        if !passive {
            SetForegroundWindow(h);
        }
    }
}
#[derive(Default)]
pub struct Overlay {
    window: Option<WindowHandle<Capsule>>,
    phase: Option<Phase>,
}
impl Overlay {
    pub fn hide(&mut self, cx: &mut App) {
        if let Some(handle) = self.window.take() {
            let _ = handle.update(cx, |_, w, _| w.remove_window());
        }
        self.phase = None;
    }
    pub fn show(&mut self, phase: Phase, cx: &mut App) -> Result<(), String> {
        if self.phase == Some(phase) {
            return Ok(());
        }
        if let Some(handle) = self.window {
            handle
                .update(cx, |view, window, cx| {
                    if view.phase.seconds() != phase.seconds() {
                        window.set_window_title(&phase.caption());
                    }
                    if phase == Phase::Decoding {
                        view.animate = animations_enabled();
                    }
                    view.phase = phase;
                    cx.notify();
                    window.refresh();
                    unsafe { InvalidateRect(hwnd(window), std::ptr::null(), 0) };
                })
                .map_err(|e| e.to_string())?;
        } else {
            let handle = cx
                .open_window(popup_options(WIDTH, HEIGHT), |window, cx| {
                    window.set_window_title(&phase.caption());
                    cx.new(|_| Capsule {
                        phase,
                        animate: phase == Phase::Decoding && animations_enabled(),
                    })
                })
                .map_err(|e| e.to_string())?;
            show_popup(handle, None, WIDTH, HEIGHT, cx);
            self.window = Some(handle);
        }
        self.phase = Some(phase);
        Ok(())
    }
}
