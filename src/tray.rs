use crate::{native::Event, overlay, theme::Palette};
use gpui::{prelude::*, *};
use windows_sys::Win32::Foundation::POINT;

const WIDTH: i32 = 168;
const ROW_HEIGHT: i32 = 36;
const ITEMS: [(&str, Event); 2] = [("打开设置", Event::Show), ("退出 Voice", Event::Exit)];
const HEIGHT: i32 = ROW_HEIGHT * ITEMS.len() as i32 + 10;

#[derive(Default)]
pub struct Menu(Option<WindowHandle<MenuView>>);

impl Menu {
    pub fn show(&mut self, anchor: POINT, tx: async_channel::Sender<Event>, cx: &mut App) {
        if let Some(previous) = self.0.take() {
            let _ = previous.update(cx, |_, window, _| window.remove_window());
        }
        if let Ok(menu) = cx.open_window(overlay::popup_options(WIDTH, HEIGHT), |window, cx| {
            window.set_window_title("Voice托盘菜单");
            cx.new(|cx| {
                let focus = cx.focus_handle();
                focus.focus(window);
                cx.observe_window_activation(window, |_, window, _| {
                    if !window.is_window_active() {
                        window.remove_window();
                    }
                })
                .detach();
                cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                    .detach();
                MenuView { tx, focus }
            })
        }) {
            overlay::show_popup(menu, Some(anchor), WIDTH, HEIGHT, cx);
            self.0 = Some(menu);
        }
    }
}

struct MenuView {
    tx: async_channel::Sender<Event>,
    focus: FocusHandle,
}

impl MenuView {
    fn select(&self, event: Event, window: &mut Window) {
        window.remove_window();
        let _ = self.tx.try_send(event);
    }
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_appearance(window.appearance());
        div()
            .size_full()
            .rounded_lg()
            .border_1()
            .border_color(rgb(palette.border))
            .bg(rgb(palette.menu))
            .p_1()
            .text_color(rgb(palette.text))
            .font_family("Microsoft YaHei UI")
            .text_sm()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => window.remove_window(),
                    "up" => window.focus_prev(),
                    "down" => window.focus_next(),
                    "tab" if event.keystroke.modifiers.shift => window.focus_prev(),
                    "tab" => window.focus_next(),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .children(ITEMS.map(|(label, action)| {
                div()
                    .id(label)
                    .flex()
                    .items_center()
                    .h(px(ROW_HEIGHT as f32))
                    .px_2()
                    .rounded_md()
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(palette.hover)))
                    .focus(move |style| style.bg(rgb(palette.focus)))
                    .child(label)
                    .on_click(cx.listener(move |view, _, window, _| view.select(action, window)))
                    .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            view.select(action, window);
                            cx.stop_propagation();
                        }
                    }))
            }))
    }
}
