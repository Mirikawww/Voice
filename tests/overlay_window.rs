// A real UI-thread integration test: GPU rendering and Win32 focus behavior cannot
// be verified by a headless GPUI TestAppContext.
#[path = "../src/overlay.rs"]
mod overlay;
#[path = "../src/waveform.rs"]
mod waveform;
use gpui::*;
use overlay::{Overlay, Phase};
use std::time::Duration;
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};
fn main() {
    Application::new().run(|cx|{cx.open_window(WindowOptions{show:false,focus:false,..Default::default()},|_,cx|cx.new(|_|EmptyView)).unwrap();cx.spawn(async |cx|{
    let mut hud=Overlay::default();
    let focus=unsafe{GetForegroundWindow()};
    for (phase,title) in [(Phase::Recording(6, waveform::Waveform::from_samples(&[0; 7], 1)),"正在录音　00:06"),(Phase::Recording(7, waveform::Waveform::from_samples(&[0, 500, 8000, 2100, 20000, 5000, 300], 1)),"正在录音　00:07"),(Phase::Decoding,"处理中")] {
        cx.update(|cx|hud.show(phase,cx)).unwrap().unwrap();
        cx.background_executor().timer(if phase == Phase::Decoding { Duration::from_millis(2250) } else { Duration::from_millis(650) }).await;
        let title:Vec<u16>=title.encode_utf16().chain(Some(0)).collect();
        unsafe{let h=FindWindowW(w!("Zed::Window"),title.as_ptr());assert!(!h.is_null(),"GPUI overlay missing");assert_ne!(IsWindowVisible(h),0);assert_ne!(h,GetForegroundWindow());assert_eq!(GetForegroundWindow(),focus);assert_eq!(SendMessageW(h,WM_NCHITTEST,0,0),HTTRANSPARENT as isize);let mut rect=windows_sys::Win32::Foundation::RECT::default();GetWindowRect(h,&mut rect);println!("GPUI capsule at {},{} size {}x{}",rect.left,rect.top,rect.right-rect.left,rect.bottom-rect.top);}
    }
    cx.update(|cx|hud.hide(cx)).unwrap();cx.background_executor().timer(Duration::from_millis(150)).await;
    assert!(unsafe{FindWindowW(w!("Zed::Window"),w!("处理中"))}.is_null());
    println!("PASS GPUI rendering lifecycle: recording, decoding, no activation, hit-test passthrough, closed on idle");cx.update(|cx|cx.quit()).unwrap();
}).detach();});
}
