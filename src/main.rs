#![windows_subsystem = "windows"]
mod hotkeys;
mod models;
mod native;
mod overlay;
mod sherpa;
mod streaming;
mod theme;
mod tray;
use hotkeys::{DEFAULT, Shortcut};
use overlay::Phase;
mod voice;
mod waveform;

use gpui::{prelude::*, *};
use native::{Desktop, Event, Instance, Target};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::OsStr, path::PathBuf};
use theme::Palette;
use voice::{Decode, Recording};

const LANGS: [(&str, &str); 3] = [("简体中文", "zh"), ("English", "en"), ("自动识别", "auto")];
const SETTINGS_ACTION_WIDTH: Pixels = px(96.);

enum Session {
    Idle,
    Recording(Recording, PathBuf, Option<streaming::Stream>),
    Decoding(Decode),
    FinishingStream(streaming::Stream),
}
enum ModelUpdate {
    Progress(u64),
    Ready(Result<PathBuf, String>),
}
struct ModelJob {
    index: usize,
    downloaded: Option<u64>,
}
#[derive(Clone, Copy)]
enum Action {
    Cancel,
    Copy,
    ToggleModels,
    SelectModel(usize),
    ImportModel,
    ToggleLanguage,
    Language(usize),
    EditShortcut,
    ResetShortcut,
    SaveShortcut,
    CancelShortcut,
    ToggleStartup,
}
struct Dictation {
    palette: Palette,
    desktop: Desktop,
    hud: overlay::Overlay,
    tray: tray::Menu,
    root: PathBuf,
    model: Option<PathBuf>,
    models_open: bool,
    model_job: Option<ModelJob>,
    model_error: String,
    lang: usize,
    language_choice: Option<usize>,
    language_button_focus: FocusHandle,
    settings_error: String,
    startup_enabled: bool,
    session: Session,
    draft: Option<Shortcut>,
    editor_focus: FocusHandle,
    edit_button_focus: FocusHandle,
    shortcut_error: String,
    target: Option<Target>,
    pending_copy: Option<String>,
    stream_submitted: bool,
    stream_blocked: bool,
    stream_pending: String,
}
impl Dictation {
    fn new(
        desktop: Desktop,
        root: PathBuf,
        rx: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let configured = PathBuf::from(native::setting("model"));
        let managed = models::MODELS
            .iter()
            .position(|model| configured == model.path());
        let model = managed
            .is_none()
            .then_some(configured)
            .filter(|path| path.is_file());
        let cached = managed
            .or_else(|| (model.is_none() && models::MODELS[0].path().is_file()).then_some(0));
        let lang = match native::setting("language").to_str() {
            Some("2") => 1,
            Some("3") => 2,
            _ => 0,
        };
        cx.spawn(async move |view, cx| {
            while let Ok(event) = rx.recv().await {
                if view.update(cx, |s, cx| s.event(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let settings_error = if desktop.current_hotkey().is_none() {
            format!("{} 无法注册，请更改快捷键。", desktop.preferred)
        } else {
            String::new()
        };
        let editor_focus = cx.focus_handle();
        cx.on_focus_in(&editor_focus, window, |view, _, _| {
            if view.draft.is_some() {
                view.desktop.recording_shortcut(true);
            }
        })
        .detach();
        cx.on_focus_out(&editor_focus, window, |view, _, _, _| {
            if view.draft.is_some() {
                view.desktop.recording_shortcut(false);
            }
        })
        .detach();
        cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                let enabled = native::startup_enabled();
                if view.startup_enabled != enabled {
                    view.startup_enabled = enabled;
                    cx.notify();
                }
            } else if view.language_choice.take().is_some() {
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_appearance(window, |view, window, cx| {
            view.palette = Palette::for_appearance(window.appearance());
            cx.notify();
        })
        .detach();
        let mut view = Self {
            palette: Palette::for_appearance(window.appearance()),
            desktop,
            hud: Default::default(),
            tray: Default::default(),
            root,
            model,
            models_open: false,
            model_job: None,
            model_error: String::new(),
            lang,
            language_choice: None,
            language_button_focus: cx.focus_handle(),
            settings_error,
            startup_enabled: native::startup_enabled(),
            session: Session::Idle,
            draft: None,
            editor_focus,
            edit_button_focus: cx.focus_handle(),
            shortcut_error: String::new(),
            target: None,
            pending_copy: None,
            stream_submitted: false,
            stream_blocked: false,
            stream_pending: String::new(),
        };
        if let Some(index) = cached {
            view.prepare_model(index, false, cx);
        }
        view
    }
    fn idle(&self) -> bool {
        matches!(self.session, Session::Idle)
    }
    fn activate_model(&mut self, path: PathBuf) -> Result<(), String> {
        native::save_setting("model", path.as_os_str()).map_err(|error| error.to_string())?;
        self.model = Some(path);
        self.settings_error.clear();
        Ok(())
    }
    fn prepare_model(&mut self, index: usize, allow_download: bool, cx: &mut Context<Self>) {
        self.model_error.clear();
        self.model_job = Some(ModelJob {
            index,
            downloaded: None,
        });
        let (tx, rx) = async_channel::unbounded();
        cx.background_executor()
            .spawn(async move {
                let model = &models::MODELS[index];
                let path = model.path();
                let result = match model.verify(&path) {
                    Err(_) if allow_download => {
                        let _ = tx.try_send(ModelUpdate::Progress(0));
                        let mut last_percent = Some(0);
                        model.download(&path, |bytes| {
                            let percent = bytes * 100 / model.bytes();
                            if last_percent != Some(percent) {
                                last_percent = Some(percent);
                                let _ = tx.try_send(ModelUpdate::Progress(bytes));
                            }
                        })
                    }
                    checked => checked,
                }
                .map(|()| path)
                .map_err(|error| error.to_string());
                let _ = tx.try_send(ModelUpdate::Ready(result));
            })
            .detach();
        cx.spawn(async move |view, cx| {
            while let Ok(update) = rx.recv().await {
                if view
                    .update(cx, |view, cx| {
                        match update {
                            ModelUpdate::Progress(bytes) => {
                                if let Some(job) = &mut view.model_job {
                                    job.downloaded = Some(bytes);
                                }
                            }
                            ModelUpdate::Ready(result) => {
                                view.model_job = None;
                                let result = result.and_then(|path| {
                                    if allow_download {
                                        view.activate_model(path)
                                    } else {
                                        view.model = Some(path);
                                        Ok(())
                                    }
                                });
                                if let Err(error) = result {
                                    view.model_error = format!("模型未启用：{error}");
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    fn close_shortcut_editor(&mut self, window: &mut Window) {
        self.desktop.recording_shortcut(false);
        self.draft = None;
        self.edit_button_focus.focus(window);
    }
    fn cancel(&mut self, cx: &mut App) {
        self.stream_pending.clear();
        self.hud.hide(cx);
        self.session = Session::Idle;
        self.desktop.tick_every(None);
        self.target = None;
    }
    fn error(&mut self, msg: String, cx: &mut App) {
        self.cancel(cx);
        self.desktop.notify(&msg);
        self.settings_error = msg;
    }
    fn toggle(&mut self, target: Option<Target>, cx: &mut App) -> Result<(), String> {
        match &self.session {
            Session::Decoding(_) | Session::FinishingStream(_) => return Ok(()),
            Session::Idle => {
                self.settings_error.clear();
                let model = self
                    .model
                    .clone()
                    .filter(|path| {
                        models::by_path(path)
                            .map_or_else(|| path.is_file(), |model| model.is_installed(path))
                    })
                    .ok_or_else(|| {
                        if self.model_job.is_some() {
                            "模型正在准备，请稍后再试。".to_owned()
                        } else {
                            "请先在设置中下载或导入语音模型。".to_owned()
                        }
                    })?;
                let r = Recording::start()?;
                let stream = if models::by_path(&model)
                    .is_some_and(|model| model.engine == models::Engine::XAsrStreaming)
                {
                    self.stream_submitted = false;
                    self.stream_blocked = false;
                    self.stream_pending.clear();
                    Some(
                        streaming::Stream::start(&model)
                            .map_err(|error| format!("无法启动 X-ASR：{error}"))?,
                    )
                } else {
                    None
                };
                self.language_choice = None;
                self.target = target.filter(|t| t.window != self.desktop.hwnd);
                self.session = Session::Recording(r, model, stream);
                self.desktop.tick_every(Some(40));
                self.hud
                    .show(Phase::Recording(0, waveform::Waveform::default()), cx)?;
            }
            Session::Recording(..) => {
                let Session::Recording(mut r, model, stream) =
                    std::mem::replace(&mut self.session, Session::Idle)
                else {
                    unreachable!()
                };
                if let Some(mut stream) = stream {
                    stream.push(r.finish()?)?;
                    stream.finish();
                    self.session = Session::FinishingStream(stream);
                    self.hud.show(Phase::Decoding, cx)?;
                    return Ok(());
                }
                let dir = tempfile::Builder::new()
                    .prefix("Voice-")
                    .tempdir()
                    .map_err(|e| e.to_string())?;
                r.save(&dir.path().join("input.wav"))?;
                let decode = Decode::start(&self.root, &model, LANGS[self.lang].1, dir)
                    .map_err(|e| format!("无法启动识别引擎：{e}"))?;
                self.session = Session::Decoding(decode);
                self.desktop.tick_every(Some(250));
                self.hud.show(Phase::Decoding, cx)?;
            }
        }
        Ok(())
    }
    fn tick(&mut self, cx: &mut App) -> Result<bool, String> {
        match &mut self.session {
            Session::Idle => return Ok(false),
            Session::Recording(r, _, stream) => {
                let elapsed = r.start.elapsed();
                if elapsed < voice::LIMIT {
                    let (waveform, samples) = r.capture()?;
                    let segments = if let Some(stream) = stream {
                        stream.push(samples)?;
                        stream.poll()?.0
                    } else {
                        Vec::new()
                    };
                    self.hud
                        .show(Phase::Recording(elapsed.as_secs(), waveform), cx)?;
                    self.submit_stream(segments, false);
                    return Ok(false);
                }
                self.toggle(None, cx)?;
            }
            Session::Decoding(d) => {
                let Some(s) = d.poll()? else { return Ok(false) };
                let text = if self.lang == 0 {
                    native::simplified(s)
                } else {
                    s
                };
                let sent = self.target.is_some_and(|t| t.insert(&text));
                if self.target.is_some() && !sent {
                    self.desktop
                        .notify("原输入框不可用，打开 Voice即可复制文字。")
                };
                self.pending_copy = (!sent).then_some(text);
                self.cancel(cx);
            }
            Session::FinishingStream(stream) => {
                let (segments, done) = stream.poll()?;
                let ready = done && !(Target::modifiers_down() && stream.waiting_for_key_release());
                self.submit_stream(segments, ready);
                if !ready {
                    return Ok(false);
                }
                if !self.stream_pending.is_empty() {
                    if self.target.is_some() {
                        self.desktop
                            .notify("原输入框不可用，打开 Voice即可复制未上屏的文字。");
                    }
                    self.pending_copy = Some(std::mem::take(&mut self.stream_pending));
                } else if !self.stream_submitted {
                    return Err("未识别到语音，请再试一次。".into());
                }
                self.cancel(cx);
            }
        }
        Ok(true)
    }
    fn submit_stream(&mut self, segments: Vec<String>, finishing: bool) {
        for segment in segments {
            if (self.stream_submitted || !self.stream_pending.is_empty())
                && segment.starts_with(|ch: char| ch.is_ascii_alphanumeric())
            {
                self.stream_pending.push(' ');
            }
            if self.lang == 0 {
                self.stream_pending.push_str(&native::simplified(segment));
            } else {
                self.stream_pending.push_str(&segment);
            }
        }
        if self.stream_pending.is_empty() || self.stream_blocked {
            return;
        }
        if let Some(target) = self.target.filter(|target| target.is_current()) {
            // A shortcut's modifier may still be down when a segment arrives.
            if !finishing && Target::modifiers_down() {
                return;
            }
            if target.insert(&self.stream_pending) {
                self.stream_submitted = true;
                self.stream_pending.clear();
                return;
            }
        }
        self.stream_blocked = true;
    }
    fn event(&mut self, event: Event, cx: &mut Context<Self>) {
        let res = match event {
            Event::TrayMenu(anchor) => {
                self.tray.show(anchor, self.desktop.sender(), cx);
                return;
            }
            Event::Show => {
                self.desktop.show();
                return;
            }
            Event::Exit => {
                self.cancel(cx);
                cx.quit();
                return;
            }
            Event::Recorded(chord) => {
                if self.draft.is_none() {
                    return;
                }
                self.draft = Some(chord);
                self.shortcut_error.clear();
                Ok(true)
            }
            Event::InvalidRecording => {
                if self.draft.is_none() {
                    return;
                }
                self.shortcut_error = "修饰键与普通键不能同时双击，请重新录制。".into();
                Ok(true)
            }
            Event::Cancel => {
                if self.idle() {
                    return;
                }
                self.cancel(cx);
                Ok(true)
            }
            Event::Tick => self.tick(cx),
            Event::Toggle(t) => {
                if self.draft.is_some() && t.window == self.desktop.hwnd {
                    self.draft = self.desktop.current_hotkey();
                    self.shortcut_error.clear();
                    Ok(true)
                } else {
                    self.desktop.recording_shortcut(false);
                    self.draft = None;
                    self.toggle(Some(t), cx).map(|_| true)
                }
            }
        };
        match res {
            Ok(false) => return,
            Err(e) => self.error(e, cx),
            _ => (),
        }
        cx.notify();
    }
    fn act(&mut self, a: Action, window: &mut Window, cx: &mut Context<Self>) {
        match a {
            Action::EditShortcut if self.idle() => {
                self.draft = Some(
                    self.desktop
                        .current_hotkey()
                        .unwrap_or(self.desktop.preferred),
                );
                self.shortcut_error.clear();
                self.editor_focus.focus(window);
            }
            Action::ResetShortcut => {
                self.draft = Some(DEFAULT);
                self.shortcut_error.clear();
            }
            Action::CancelShortcut => self.close_shortcut_editor(window),
            Action::SaveShortcut => {
                if let Some(key) = self.draft {
                    match self.desktop.set_hotkey(key) {
                        Ok(()) => {
                            self.close_shortcut_editor(window);
                            self.settings_error.clear();
                        }
                        Err(e) => self.shortcut_error = e,
                    }
                }
            }
            Action::Cancel => return self.event(Event::Cancel, cx),
            Action::ToggleStartup => {
                if let Err(error) = native::set_startup(!native::startup_enabled()) {
                    self.settings_error = format!("无法更新开机自启动：{error}");
                }
                self.startup_enabled = native::startup_enabled();
            }
            Action::Copy => {
                if let Some(text) = self.pending_copy.take() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            Action::ToggleModels => self.models_open = !self.models_open,
            Action::SelectModel(index) if self.idle() && self.model_job.is_none() => {
                self.prepare_model(index, true, cx);
            }
            Action::ImportModel if self.idle() && self.model_job.is_none() => {
                if let Some(path) = native::pick_model(self.desktop.hwnd) {
                    self.model_error = self.activate_model(path).err().unwrap_or_default();
                }
            }
            Action::ToggleLanguage if self.idle() => {
                self.language_choice = self.language_choice.is_none().then_some(self.lang);
                self.language_button_focus.focus(window);
            }
            Action::Language(i) if self.idle() && self.language_choice.is_some() => {
                self.language_choice = None;
                self.language_button_focus.focus(window);
                match native::save_setting("language", OsStr::new(&(i + 1).to_string())) {
                    Ok(()) => self.lang = i,
                    Err(e) => self.settings_error = e.to_string(),
                }
            }
            _ => (),
        };
        cx.notify();
    }
    fn settings_view(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .pb_2()
                    .text_3xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("设置"),
            )
            .child(self.shortcut_view(cx))
            .child(self.model_view(cx))
            .child(
                self.settings_section().child(
                    Self::settings_row()
                        .child("识别语言")
                        .child(self.language_dropdown(cx)),
                ),
            )
            .child(
                self.settings_section().child(
                    Self::settings_row().child("开机自启动").child(
                        self.button(
                            if self.startup_enabled {
                                "已开启"
                            } else {
                                "已关闭"
                            },
                            Action::ToggleStartup,
                            self.startup_enabled,
                            true,
                            cx,
                        )
                        .id("launch-at-login")
                        .w(SETTINGS_ACTION_WIDTH)
                        .text_center(),
                    ),
                ),
            )
            .when(!self.idle() || self.pending_copy.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pt_2()
                        .when(!self.idle(), |d| {
                            d.child(self.button("取消本次", Action::Cancel, false, true, cx))
                        })
                        .when(self.pending_copy.is_some(), |d| {
                            d.child(self.button("复制本次文字", Action::Copy, false, true, cx))
                        }),
                )
            })
            .when(!self.settings_error.is_empty(), |d| {
                d.child(div().text_sm().child(self.settings_error.clone()))
            })
    }
    fn model_view(&self, cx: &Context<Self>) -> Div {
        let active = self.model.as_deref();
        let current = active.map_or_else(
            || "未配置模型".into(),
            |path| {
                models::MODELS
                    .iter()
                    .find(|model| model.path() == path)
                    .map_or_else(
                        || {
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        },
                        |model| model.name.into(),
                    )
            },
        );
        let status = self.model_job.as_ref().map_or(current, |job| {
            let model = &models::MODELS[job.index];
            match job.downloaded {
                Some(bytes) if bytes < model.bytes() => {
                    format!("正在下载 {} · {}%", model.name, bytes * 100 / model.bytes())
                }
                _ => format!("正在校验 {}", model.name),
            }
        });
        let can_select = self.idle() && self.model_job.is_none();
        self.settings_section()
            .child(
                Self::settings_row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child("本地模型")
                            .child(
                                div()
                                    .text_sm()
                                    .truncate()
                                    .text_color(rgb(self.palette.muted))
                                    .child(status),
                            ),
                    )
                    .child(
                        self.button(
                            if self.models_open {
                                "收起模型"
                            } else {
                                "选择模型"
                            },
                            Action::ToggleModels,
                            false,
                            true,
                            cx,
                        )
                        .w(SETTINGS_ACTION_WIDTH)
                        .text_center(),
                    ),
            )
            .when(!self.model_error.is_empty(), |d| {
                d.child(div().text_sm().child(self.model_error.clone()))
            })
            .when(self.models_open, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .pt_1()
                        .children(models::MODELS.iter().enumerate().map(|(index, model)| {
                            let path = model.path();
                            let selected = active == Some(path.as_path());
                            let label = if selected {
                                "使用中"
                            } else if model.is_installed(&path) {
                                "启用"
                            } else {
                                "下载"
                            };
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_sm()
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .child(model.name)
                                        .when(model.engine == models::Engine::SenseVoice, |d| {
                                            d.child(div().text_xs().text_color(rgb(self.palette.muted)).child(
                                                "阿里巴巴通义实验室 · FunASR Model License 1.1",
                                            ))
                                        }),
                                )
                                .child(
                                    div().mx_2().flex_shrink_0().text_color(rgb(self.palette.muted)).child(
                                        format!("{:.0} MB", model.bytes() as f64 / 1_000_000.),
                                    ),
                                )
                                .child(
                                    self.button(
                                        label,
                                        Action::SelectModel(index),
                                        false,
                                        can_select && !selected,
                                        cx,
                                    )
                                    .id(("download-model", index))
                                    .flex_shrink_0()
                                    .w(px(72.))
                                    .py_1()
                                    .text_center(),
                                )
                        }))
                        .child(
                            div().flex().justify_end().child(
                                self.button(
                                    "导入本地模型",
                                    Action::ImportModel,
                                    false,
                                    can_select,
                                    cx,
                                )
                                .py_1(),
                            ),
                        ),
                )
            })
    }
    fn language_dropdown(&self, cx: &Context<Self>) -> Div {
        let width = px(132.);
        let arrow_color = rgb(self.palette.text);
        let chevron = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let mut path = PathBuilder::stroke(px(1.5));
                path.move_to(bounds.origin + point(px(1.), px(3.)));
                path.line_to(bounds.origin + point(px(5.), px(7.)));
                path.line_to(bounds.origin + point(px(9.), px(3.)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, arrow_color);
                }
            },
        )
        .size(px(10.));

        div()
            .relative()
            .w(width)
            .child(
                self.button(
                    LANGS[self.lang].0,
                    Action::ToggleLanguage,
                    false,
                    self.idle(),
                    cx,
                )
                .track_focus(&self.language_button_focus)
                .occlude()
                .flex()
                .items_center()
                .justify_between()
                .child(chevron)
                .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                    if !view.idle() {
                        return;
                    }
                    match event.keystroke.key.as_str() {
                        "down" => {
                            view.language_choice = Some(
                                view.language_choice
                                    .map_or(view.lang, |i| (i + 1).min(LANGS.len() - 1)),
                            );
                        }
                        "up" => {
                            view.language_choice = Some(
                                view.language_choice
                                    .map_or(view.lang, |i| i.saturating_sub(1)),
                            );
                        }
                        "escape" if view.language_choice.is_some() => {
                            view.language_choice = None;
                        }
                        _ => return,
                    }
                    cx.notify();
                    cx.stop_propagation();
                })),
            )
            .when_some(self.language_choice, |d, choice| {
                d.child(
                    div().absolute().right_0().top_0().child(deferred(
                        anchored()
                            .anchor(Corner::BottomRight)
                            .offset(point(px(0.), px(-4.)))
                            .child(
                                div()
                                    .occlude()
                                    .w(width)
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .p_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(rgb(self.palette.border))
                                    .bg(rgb(self.palette.menu))
                                    .shadow_md()
                                    .children(LANGS.iter().enumerate().map(|(i, (label, _))| {
                                        self.button(
                                            *label,
                                            Action::Language(i),
                                            i == choice,
                                            true,
                                            cx,
                                        )
                                        .id(("language-option", i))
                                        .tab_index(-1)
                                        .py_1()
                                    })),
                            ),
                    )),
                )
            })
    }
    fn settings_section(&self) -> Div {
        div()
            .py(px(6.))
            .border_b_1()
            .border_color(rgb(self.palette.border))
    }
    fn settings_row() -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .min_h(px(44.))
    }
    fn shortcut_view(&self, cx: &Context<Self>) -> Div {
        let key = self.draft.or_else(|| self.desktop.current_hotkey());
        self.settings_section()
            .flex()
            .flex_col()
            .gap_2()
            .when(self.draft.is_some(), |d| d.track_focus(&self.editor_focus))
            .child(
                Self::settings_row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child("听写快捷键")
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(if self.draft.is_some() {
                                        self.palette.text
                                    } else {
                                        self.palette.muted
                                    }))
                                    .child(
                                        key.map_or_else(|| "未启用".into(), |key| key.to_string()),
                                    ),
                            ),
                    )
                    .when(self.draft.is_none(), |d| {
                        d.child(
                            self.button("更改快捷键", Action::EditShortcut, false, self.idle(), cx)
                                .w(SETTINGS_ACTION_WIDTH)
                                .text_center()
                                .track_focus(&self.edit_button_focus),
                        )
                    })
                    .when(self.draft.is_some(), |d| {
                        d.child(
                            div()
                                .flex()
                                .gap_2()
                                .child(self.button("取消", Action::CancelShortcut, false, true, cx))
                                .child(self.button(
                                    "保存",
                                    Action::SaveShortcut,
                                    true,
                                    !self.shortcut_error.starts_with("修饰键与普通键"),
                                    cx,
                                )),
                        )
                    }),
            )
            .when(
                self.draft.is_some() && !self.shortcut_error.is_empty(),
                |d| d.child(div().text_sm().child(self.shortcut_error.clone())),
            )
            .when(self.draft.is_some(), |d| {
                d.child(
                    div().flex().justify_end().child(
                        self.button("恢复默认", Action::ResetShortcut, false, true, cx)
                            .py_1(),
                    ),
                )
            })
    }
    fn button(
        &self,
        label: impl Into<SharedString>,
        a: Action,
        accent: bool,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let label = label.into();
        let palette = self.palette;
        div()
            .id(label.clone())
            .rounded_md()
            .px_3()
            .py(px(6.))
            .text_sm()
            .bg(rgb(if accent {
                palette.selected
            } else {
                palette.control
            }))
            .text_color(rgb(if accent {
                palette.selected_text
            } else {
                palette.text
            }))
            .child(label)
            .when(enabled, |b| {
                b.tab_index(0)
                    .focus(move |f| {
                        f.bg(rgb(if accent {
                            palette.selected_hover
                        } else {
                            palette.focus
                        }))
                    })
                    .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                        if !matches!(a, Action::ToggleLanguage)
                            && matches!(event.keystroke.key.as_str(), "enter" | "space")
                        {
                            view.act(a, window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .cursor_pointer()
                    .hover(move |h| {
                        h.bg(rgb(if accent {
                            palette.selected_hover
                        } else {
                            palette.hover
                        }))
                    })
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        let action = match (a, event, view.language_choice) {
                            (Action::ToggleLanguage, ClickEvent::Keyboard(_), Some(choice)) => {
                                Action::Language(choice)
                            }
                            _ => a,
                        };
                        view.act(action, window, cx);
                    }))
            })
            .when(!enabled, |b| b.opacity(0.45))
    }
}
impl Render for Dictation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("settings")
            .overflow_y_scroll()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.language_choice.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "tab" => {
                        if view.language_choice.take().is_some() {
                            cx.notify();
                        }
                        if event.keystroke.modifiers.shift {
                            window.focus_prev()
                        } else {
                            window.focus_next()
                        }
                    }
                    "escape" => {
                        if view.language_choice.take().is_some() {
                            cx.notify();
                        } else if view.draft.is_some() {
                            view.act(Action::CancelShortcut, window, cx);
                        } else if view.idle() {
                            view.desktop.hide()
                        } else {
                            view.event(Event::Cancel, cx)
                        }
                    }
                    _ => return,
                };
                cx.stop_propagation();
            }))
            .size_full()
            .font_family("Microsoft YaHei UI")
            .text_color(rgb(self.palette.text))
            .bg(rgb(self.palette.surface))
            .px_4()
            .py_3()
            .child(self.settings_view(cx))
    }
}
fn main() {
    if let Some(code) = streaming::worker_exit_code() {
        std::process::exit(code);
    }
    if let Err(e) = run() {
        native::failure(&e)
    }
}
fn run() -> Result<(), String> {
    let autostart = std::env::args_os()
        .skip(1)
        .any(|arg| arg == native::STARTUP_ARG);
    let root = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("程序目录无效")?
        .to_owned();
    let Some(_instance) = Instance::acquire(!autostart).map_err(|e| e.to_string())? else {
        return Ok(());
    };
    native::set_taskbar_identity()?;
    Application::new().run(move |cx| {
        let settings_size = size(px(440.), px(336.));
        let bounds = Bounds::centered(None, settings_size, cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(384.), px(256.))),
                show: !autostart,
                focus: !autostart,
                titlebar: Some(TitlebarOptions {
                    title: Some("Voice".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |win, cx| {
                if autostart {
                    // GPUI defers its initial placement for hidden Windows windows.
                    win.resize(settings_size);
                }
                let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(win)
                    .expect("Windows HWND")
                    .as_raw()
                else {
                    unreachable!()
                };
                let (tx, rx) = async_channel::unbounded();
                let desktop = Desktop::attach(handle.hwnd.get() as _, tx).unwrap_or_else(|e| {
                    native::failure(&e.to_string());
                    std::process::exit(1)
                });
                cx.new(|cx| Dictation::new(desktop, root, rx, win, cx))
            },
        );
        if let Err(e) = window {
            native::failure(&format!("无法创建 GPUI 窗口：{e}"));
            cx.quit()
        }
    });
    Ok(())
}
