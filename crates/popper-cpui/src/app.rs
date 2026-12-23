use crate::{
    bridge::{CpuiActionSink, UiEvent, spawn_selection_loop},
    desktop::{DesktopEvent, DesktopIntegration},
    platform::{self, WindowPlacement},
    theme, ui,
};
use cpui::{App, AppControl, Ui, Window};
use popper_core::{
    actions::ActionService,
    models::{
        ApplicationFilterSettings, FilterMode, PublicSettings, ResultDismissMode, WindowSize,
    },
    selection::{SelectionEvent, SelectionMonitor, SourceApplication},
    settings::SettingsRepository,
};
use popper_core::{
    actions::{ChatRole, ConversationTurn},
    models::{
        ActionKind, ActionOutputMode, ActionSnapshotStatus, ExecuteActionRequest, Point,
        TranslationLanguage,
    },
    selection::SelectionPayload,
};
use std::{
    collections::VecDeque,
    sync::{Arc, mpsc::Receiver},
    time::{Duration, Instant},
};
use ui::toolbar::ToolbarState;

use ui::result::ResultSessionState;
pub fn window_toolbar() -> Window {
    Window::named("selection-toolbar")
}
pub fn window_quick_ask() -> Window {
    Window::named("quick-ask")
}
pub fn window_settings() -> Window {
    Window::named("settings")
}
pub fn window_result(id: &str) -> Window {
    Window::named(("selection-result", id.to_owned()))
}

pub struct RuntimeDiagnostics {
    pub shortcut: Option<String>,
    pub selection: Option<String>,
    pub trusted: bool,
}
struct HeadlessActionSession {
    session_id: String,
    window_label: String,
    output_mode: ActionOutputMode,
}
pub struct PopperApp {
    headless_sessions: Vec<HeadlessActionSession>,
    pub settings: Arc<SettingsRepository>,
    pub(crate) actions: ActionService,
    pub(crate) sink: CpuiActionSink,
    rx: Receiver<UiEvent>,
    desktop: DesktopIntegration,
    selection_monitor: Option<SelectionMonitor>,
    pub public_settings: PublicSettings,
    pub diagnostics: RuntimeDiagnostics,
    pub actions_enabled: bool,
    pub toolbar: ToolbarState,
    pub(crate) result_sessions: VecDeque<ResultSessionState>,
    fonts: Option<cpui::FontSystem>,
    theme: Option<cpui::Theme>,
    pending_close: Vec<Window>,
    pub settings_ui: ui::settings::SettingsUiState,
    pub settings_focus: Option<String>,
    pub settings_guidance: Option<String>,
    pending_quit: bool,
    initial_launch_flags: Vec<DesktopEvent>,
    pub quick_ask: ui::quick_ask::QuickAskState,
}
impl PopperApp {
    fn show_tray(s: &PublicSettings) -> bool {
        s.background_enabled && s.tray_enabled
    }

    pub fn new(
        settings: Arc<SettingsRepository>,
        actions: ActionService,
        sink: CpuiActionSink,
        rx: Receiver<UiEvent>,
        desktop: DesktopIntegration,
        initial_launch_flags: Vec<DesktopEvent>,
    ) -> Result<Self, String> {
        let mut state = Self::build(settings, actions, sink, rx, desktop, initial_launch_flags)?;
        let trusted = SelectionMonitor::is_accessibility_trusted();
        if !state.public_settings.background_enabled && state.initial_launch_flags.is_empty() {
            state.initial_launch_flags.push(DesktopEvent::Settings);
        }
        if Self::show_tray(&state.public_settings) {
            state.desktop.set_tray_enabled(true, trusted, None)
        }
        state.diagnostics.trusted = trusted;
        state.diagnostics.shortcut = state
            .desktop
            .sync_quick_ask_shortcut(Some(&state.public_settings.quick_ask_shortcut));
        state.start_monitor();
        Ok(state)
    }
    pub(crate) fn build(
        settings: Arc<SettingsRepository>,
        actions: ActionService,
        sink: CpuiActionSink,
        rx: Receiver<UiEvent>,
        desktop: DesktopIntegration,
        initial_launch_flags: Vec<DesktopEvent>,
    ) -> Result<Self, String> {
        let public_settings = settings.get_public_settings().map_err(|e| e.to_string())?;
        let state = Self {
            settings,
            actions,
            sink,
            rx,
            desktop,
            selection_monitor: None,
            public_settings,
            diagnostics: RuntimeDiagnostics {
                shortcut: None,
                selection: None,
                trusted: true,
            },
            actions_enabled: true,
            toolbar: ToolbarState::default(),
            headless_sessions: Vec::new(),
            result_sessions: VecDeque::new(),
            fonts: None,
            theme: None,
            pending_close: vec![],
            settings_ui: Default::default(),
            settings_focus: None,
            settings_guidance: None,
            pending_quit: false,
            initial_launch_flags,
            quick_ask: Default::default(),
        };
        Ok(state)
    }
    fn start_monitor(&mut self) {
        let monitor = SelectionMonitor::new(crate::desktop::ID)
            .map_err(|e| e.to_string())
            .and_then(|mut m| {
                m.start().map_err(|e| e.to_string())?;
                spawn_selection_loop(&mut m, self.sink.clone())?;
                Ok(m)
            });
        match monitor {
            Ok(m) => {
                self.selection_monitor = Some(m);
                self.diagnostics.selection = None
            }
            Err(e) => self.diagnostics.selection = Some(e),
        }
    }
    fn open(&self, app: &mut AppControl<'_>, w: Window) {
        if app.windows().contains(&w) {
            app.show_window(w);
            if w != window_toolbar() {
                app.focus_window(w);
            }
            return;
        }
        let opts = if w == window_toolbar() {
            self.toolbar.options(&self.public_settings)
        } else if w == window_quick_ask() {
            platform::quick_ask_window_options()
        } else {
            platform::settings_window_options()
        };
        let (light, dark) = theme::themes(&self.public_settings);
        app.open_window(w, opts.themes(light, dark))
    }
    pub fn refresh_settings(&mut self, next: PublicSettings, waker: Option<cpui::Waker>) {
        if Self::show_tray(&self.public_settings) != Self::show_tray(&next) {
            self.desktop
                .set_tray_enabled(Self::show_tray(&next), self.diagnostics.trusted, waker);
        }
        if self.public_settings.quick_ask_shortcut != next.quick_ask_shortcut {
            self.diagnostics.shortcut = self
                .desktop
                .sync_quick_ask_shortcut(Some(&next.quick_ask_shortcut));
        }
        self.public_settings = next;
    }
    pub fn apply_settings_update(
        &mut self,
        ui: &mut Ui<'_>,
        update: popper_core::models::SettingsUpdate,
    ) -> bool {
        self.accept_settings(ui, self.settings.update(update))
    }
    pub fn accept_settings(
        &mut self,
        ui: &mut Ui<'_>,
        result: Result<PublicSettings, impl ToString>,
    ) -> bool {
        match result {
            Ok(next) => {
                let changed = self.public_settings.result.font_size != next.result.font_size;
                self.refresh_settings(next, Some(ui.waker()));
                if changed {
                    let (light, dark) = theme::themes(&self.public_settings);
                    ui.set_themes(light, dark);
                }
                self.settings_ui.status.clear();
                true
            }
            Err(e) => {
                self.settings_ui.status = e.to_string();
                false
            }
        }
    }
    pub fn open_settings_with_guidance(
        &mut self,
        ui: &mut Ui<'_>,
        focus: Option<&str>,
        notice: Option<String>,
    ) {
        self.settings_focus = focus.map(str::to_owned);
        self.settings_guidance = notice;
        if ui.is_window_open(window_settings()) {
            self.initial_launch_flags.push(DesktopEvent::Settings);
            ui.request_repaint();
        } else {
            let (light, dark) = theme::themes(&self.public_settings);
            ui.open_window(
                window_settings(),
                platform::settings_window_options().themes(light, dark),
            );
        }
    }
    fn clear_toolbar(&mut self) {
        platform::clear_toolbar_native();
        self.toolbar = ToolbarState::default();
    }
    fn select(&mut self, app: &mut AppControl<'_>, payload: SelectionPayload) {
        if !self.actions_enabled
            || payload.text.trim().is_empty()
            || !allows_selection_source(&self.public_settings.filter, &payload.source_app)
        {
            return;
        }
        platform::reset_toolbar_position();
        self.toolbar = ToolbarState::new(payload);
        self.open(app, window_toolbar())
    }
    fn action_placement(&self, cursor: Option<&Point>) -> WindowPlacement {
        let anchor = cursor
            .map(|p| (p.x as f64, p.y as f64))
            .or_else(platform::current_cursor_position);
        if self.public_settings.result.follow_cursor {
            anchor
                .map(|(x, y)| WindowPlacement::FollowCursor(x, y))
                .unwrap_or(WindowPlacement::CenterOnPoint(None))
        } else {
            WindowPlacement::CenterOnPoint(anchor)
        }
    }
    pub fn launch_action(
        &mut self,
        ui: &mut Ui<'_>,
        action_id: &str,
        text: String,
        cursor: Option<Point>,
        target_language: Option<TranslationLanguage>,
    ) -> Result<String, String> {
        self.launch(
            ui,
            self.action_placement(cursor.as_ref()),
            action_id,
            text,
            cursor,
            target_language,
            None,
        )
    }
    pub fn launch_ask_with_selection(
        &mut self,
        ui: &mut Ui<'_>,
        selection_text: String,
        question: String,
        cursor: Option<Point>,
    ) -> Result<String, String> {
        self.launch(
            ui,
            self.action_placement(cursor.as_ref()),
            &self.ask_action_id(),
            selection_text,
            cursor,
            None,
            Some((question, vec![])),
        )
    }
    pub fn launch_quick_ask(
        &mut self,
        ui: &mut Ui<'_>,
        question: String,
        attachments: Vec<popper_core::quick_ask::Attachment>,
        origin: Option<(f64, f64)>,
    ) -> Result<String, String> {
        if question.trim().is_empty() && attachments.is_empty() {
            return Err("请输入问题或添加附件".into());
        }
        if question.trim().chars().count() > 20_000 {
            return Err("问题不能超过 20,000 个字符".into());
        }
        self.launch(
            ui,
            match origin {
                Some((x, y)) => WindowPlacement::AroundCenter(x, y),
                None => WindowPlacement::CenterOnPoint(platform::current_cursor_position()),
            },
            &self.ask_action_id(),
            String::new(),
            origin.map(|(x, y)| Point {
                x: x.round() as i32,
                y: y.round() as i32,
            }),
            None,
            Some((question, attachments)),
        )
    }
    fn ask_action_id(&self) -> String {
        self.settings
            .get_settings()
            .actions
            .iter()
            .filter(|a| a.kind == ActionKind::Ask && a.enabled)
            .min_by_key(|a| a.id != "ask-ai")
            .map(|a| a.id.clone())
            .unwrap_or_else(|| "ask-ai".into())
    }
    fn output_error(&mut self, error: String) {
        eprintln!("{error}");
        self.settings_ui.status = error;
    }
    fn sync_headless(&mut self, id: &str, label: &str) {
        let Some(index) = self
            .headless_sessions
            .iter()
            .position(|s| s.session_id == id && s.window_label == label)
        else {
            return;
        };
        let snapshot = self.actions.get_snapshot(id);
        if snapshot
            .as_ref()
            .is_some_and(|s| s.status == ActionSnapshotStatus::Running)
        {
            return;
        }
        let session = self.headless_sessions.swap_remove(index);
        self.actions.clear_session(id);
        let Some(s) = snapshot else {
            return self.output_error("结果会话已失效".into());
        };
        match s.status {
            ActionSnapshotStatus::Error => {
                self.output_error(s.error_message.unwrap_or_else(|| "动作执行失败".into()))
            }
            ActionSnapshotStatus::Completed if !s.content.trim().is_empty() => {
                let result = match session.output_mode {
                    ActionOutputMode::Copy => platform::copy_to_clipboard(None, &s.content),
                    ActionOutputMode::Replace => {
                        platform::replace_selection_with_text(&s.content, self.sink.clone())
                    }
                    ActionOutputMode::Popup => return,
                };
                if let Err(e) = result {
                    self.output_error(e);
                }
            }
            _ => {}
        }
    }
    fn launch(
        &mut self,
        ui: &mut Ui<'_>,
        placement: WindowPlacement,
        action_id: &str,
        text: String,
        cursor: Option<Point>,
        target_language: Option<TranslationLanguage>,
        question: Option<(String, Vec<popper_core::quick_ask::Attachment>)>,
    ) -> Result<String, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let window_label = format!("selection-result-{id}");
        let request = ExecuteActionRequest {
            session_id: id.clone(),
            window_label: window_label.clone(),
            action_id: action_id.into(),
            text: text.clone(),
            cursor,
            target_language,
        };
        let output_mode = self
            .public_settings
            .actions
            .iter()
            .find(|a| question.is_none() && a.id == action_id && a.kind != ActionKind::Ask)
            .map(|a| a.output_mode)
            .unwrap_or_default();
        let start = || -> Result<_, String> {
            if question.is_some() {
                self.actions.open_ask(&self.sink, request)
            } else {
                self.actions.execute(&self.sink, request)
            }
            .map_err(|e| e.to_string())?;
            let mut ready = self
                .actions
                .begin_ready(&id, &window_label)
                .map_err(|e| e.to_string())?;
            if !self.actions.ack_ready(&self.sink, ready.ack.clone()) {
                return Err("结果会话已失效".into());
            }
            // The active answer is rendered from the snapshot, including when it finished before ready.
            if ready.snapshot.status == popper_core::models::ActionSnapshotStatus::Completed
                && ready.conversation.last().is_some_and(|turn| {
                    turn.role == ChatRole::Assistant && turn.content == ready.snapshot.content
                })
            {
                ready.conversation.pop();
            }
            if let Some((q, attachments)) = question
                && (!q.trim().is_empty() || !attachments.is_empty())
            {
                ready.conversation.push(ConversationTurn {
                    role: ChatRole::User,
                    content: q.trim().into(),
                    attachments: attachments.clone(),
                });
                self.actions
                    .continue_with_attachments(&self.sink, &id, q.trim(), attachments)
                    .map_err(|e| e.to_string())?;
            }
            Ok(ready)
        };
        let ready = start().inspect_err(|e| {
            if output_mode != ActionOutputMode::Popup {
                self.output_error(e.clone());
            }
            self.actions.clear_session(&id);
        })?;
        if output_mode != ActionOutputMode::Popup {
            self.headless_sessions.push(HeadlessActionSession {
                session_id: id.clone(),
                window_label: window_label.clone(),
                output_mode,
            });
            self.sync_headless(&id, &window_label);
            return Ok(id);
        }
        if self.result_sessions.len() >= 12
            && let Some(old) = self.result_sessions.pop_front()
        {
            self.actions.clear_session(&old.session_id);
            if !old.pending_window_open {
                // Ui can only close its own window. Dispatch other closes through AppControl.
                self.pending_close.push(window_result(&old.session_id));
                ui.request_repaint();
            }
        }
        let action_name = self
            .settings
            .get_settings()
            .actions
            .iter()
            .find(|a| a.id == action_id)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| action_id.into());
        let pinned = self.public_settings.result.default_pinned;
        let (light, dark) = theme::themes(&self.public_settings);
        let result = &self.public_settings.result;
        let is_dictionary = self
            .actions
            .dictionary_snapshot(&id)
            .is_some_and(|d| d.mode == "dictionary");
        let remembered = result.last_size.as_ref().filter(|_| result.remember_size);
        let size = if is_dictionary {
            (
                ui::result::DICT_TWO_COL_MIN_WIDTH + ui::result::DICT_OUTER_CHROME,
                remembered.map_or(480.0, |s| (s.height as f32).max(480.0)),
            )
        } else {
            remembered
                .map(|s| (s.width as f32, s.height as f32))
                .unwrap_or((520., 440.))
        };
        let (selected_provider_id, selected_model_id) =
            ready.route.map(|r| (r.provider_id, r.model_id)).unzip();
        let mut state = ResultSessionState {
            initial_placement: Some(placement),
            last_known_size: size,
            selected_provider_id,
            selected_model_id,
            target_language: (action_id == "translate").then(|| {
                target_language.unwrap_or_else(|| ui::result::target(&text, &self.public_settings))
            }),
            eudic_enabled: action_id == "translate"
                && self
                    .settings
                    .eudic_authorization()
                    .ok()
                    .flatten()
                    .is_some_and(|s| !s.is_empty()),
            session_id: id.clone(),
            window_label,
            action_id: action_id.into(),
            action_name,
            source_text: text,
            pinned,
            error: ready.snapshot.error_message.clone(),
            snapshot: Some(ready.snapshot),
            ..Default::default()
        };
        state.init_from_turns(ready.conversation);
        state.sync(&self.actions);
        if state.dictionary_loading_without_entry() {
            state.pending_window_open = true;
            self.result_sessions.push_back(state);
            return Ok(id);
        }
        if is_dictionary {
            let d = state.dictionary.as_ref();
            state.last_known_size.0 = ui::result::dictionary_window_width(
                ui.font_system(),
                &ui.theme(),
                d.and_then(|d| d.entry.as_ref()),
            );
            state.auto_sized_generation =
                d.filter(|d| d.entry.is_some()).map(|d| d.query_generation);
        }
        let options =
            platform::result_window_options(&state.action_name, pinned, state.last_known_size)
                .themes(light, dark);
        self.result_sessions.push_back(state);
        ui.open_window(window_result(&id), options);
        Ok(id)
    }

    fn sync_result(&mut self, app: &mut AppControl<'_>, session_id: &str, window_label: &str) {
        let Some(s) = self
            .result_sessions
            .iter_mut()
            .find(|s| s.session_id == session_id && s.window_label == window_label)
        else {
            return;
        };
        s.sync(&self.actions);
        if !s.pending_window_open || s.dictionary_loading_without_entry() {
            return;
        }
        s.pending_window_open = false;
        let (light, dark) = theme::themes(&self.public_settings);
        if let Some(d) = s.dictionary.as_ref().filter(|d| d.mode == "dictionary") {
            if self.fonts.is_none() {
                self.fonts = cpui::FontSystem::new(&cpui::FontSet::default()).ok();
            }
            s.last_known_size.0 = self.fonts.as_ref().map_or(
                ui::result::DICT_TWO_COL_MIN_WIDTH + ui::result::DICT_OUTER_CHROME,
                |fonts| {
                    ui::result::dictionary_window_width(
                        fonts,
                        self.theme.as_ref().unwrap_or(&light),
                        d.entry.as_ref(),
                    )
                },
            );
            s.auto_sized_generation = d.entry.as_ref().map(|_| d.query_generation);
        }
        let options = platform::result_window_options(&s.action_name, s.pinned, s.last_known_size)
            .themes(light, dark);
        app.open_window(window_result(&s.session_id), options);
    }
}
impl App for PopperApp {
    fn close_requested(&mut self, window: Window) -> bool {
        if window == window_quick_ask() {
            self.quick_ask.pending_placement = None;
            self.quick_ask.file_dialog_open = false;
        }
        if window == window_toolbar() {
            self.clear_toolbar();
        }
        if window == window_settings() {
            if !self.public_settings.background_enabled {
                self.pending_quit = true;
            }
            self.settings_ui.close();
        }
        if let Some(index) = self
            .result_sessions
            .iter()
            .position(|s| window_result(&s.session_id) == window)
            && let Some(s) = self.result_sessions.remove(index)
        {
            self.actions.clear_session(&s.session_id);
        }
        true
    }
    fn update(&mut self, app: &mut AppControl<'_>) {
        if self.pending_quit {
            app.quit();
            return;
        }
        if !self.actions_enabled && app.windows().contains(&window_toolbar()) {
            self.clear_toolbar();
            app.close_window(window_toolbar());
        }
        // Ui::close_window bypasses close_requested.
        if self.toolbar.selection.is_some() && !app.windows().contains(&window_toolbar()) {
            self.clear_toolbar();
        }
        for w in self.pending_close.drain(..) {
            app.close_window(w);
        }
        self.sink.set_waker(app.waker());
        let mut events = std::mem::take(&mut self.initial_launch_flags);
        events.extend(self.desktop.update(app.waker()));
        if app.reopened() {
            events.push(DesktopEvent::Settings)
        }
        for event in events {
            match event {
                DesktopEvent::Settings => self.open(app, window_settings()),
                DesktopEvent::Ask => {
                    self.quick_ask.pending_placement = Some(WindowPlacement::QuickAskOnPoint(
                        platform::current_cursor_position(),
                    ));
                    self.open(app, window_quick_ask())
                }
                DesktopEvent::Demo => {
                    self.sink.send(UiEvent::Selection(demo_selection()));
                }
                DesktopEvent::Quit => {
                    app.quit();
                    return;
                }
                DesktopEvent::Rejected => {
                    self.diagnostics.shortcut = Some("系统拒绝了快捷键注册".into())
                }
                DesktopEvent::Grant => {
                    SelectionMonitor::request_accessibility();
                    self.open(app, window_settings())
                }
            }
        }
        if cfg!(target_os = "macos")
            && SelectionMonitor::is_accessibility_trusted() != self.diagnostics.trusted
        {
            self.sink
                .send(UiEvent::AccessibilityChanged(!self.diagnostics.trusted));
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                UiEvent::Selection(SelectionEvent::Selection(p)) => self.select(app, p),
                UiEvent::Selection(SelectionEvent::Dismiss(d)) => {
                    if self.toolbar.ask_expanded
                        || self
                            .toolbar
                            .selection
                            .as_ref()
                            .is_some_and(|p| d.timestamp_ms <= p.timestamp_ms)
                        || (d.reason == "mouseDown"
                            && platform::point_inside_toolbar(d.mouse.x, d.mouse.y))
                    {
                        continue;
                    }
                    self.clear_toolbar();
                    app.close_window(window_toolbar())
                }
                UiEvent::Selection(SelectionEvent::RightButtonHold) => {
                    #[cfg(windows)]
                    if let Some(monitor) = &self.selection_monitor {
                        match monitor.capture_current_async() {
                            Ok(reply) => {
                                let sink = self.sink.clone();
                                std::thread::spawn(move || {
                                    let event = match reply.recv_timeout(Duration::from_secs(5)) {
                                        Ok(Ok(Some(p))) => {
                                            UiEvent::Selection(SelectionEvent::Selection(p))
                                        }
                                        Ok(Ok(None)) => return,
                                        Ok(Err(e)) => {
                                            UiEvent::SelectionMonitorError(Some(e.to_string()))
                                        }
                                        Err(e) => {
                                            UiEvent::SelectionMonitorError(Some(e.to_string()))
                                        }
                                    };
                                    sink.send(event);
                                });
                            }
                            Err(e) => self.diagnostics.selection = Some(e.to_string()),
                        }
                    }
                    #[cfg(target_os = "macos")]
                    if let Some(monitor) = &self.selection_monitor
                        && let Ok(Some(p)) = monitor.capture_current()
                    {
                        self.select(app, p);
                    }
                }
                UiEvent::SelectionMonitorError(e) => self.diagnostics.selection = e,
                UiEvent::AccessibilityChanged(v) => {
                    self.diagnostics.trusted = v;
                    if Self::show_tray(&self.public_settings) {
                        self.desktop.set_tray_enabled(true, v, Some(app.waker()))
                    }
                    if v && self.selection_monitor.is_none() {
                        self.start_monitor()
                    }
                }
                UiEvent::OutputError(error) => self.output_error(error),
                UiEvent::ActionStream {
                    event,
                    window_label,
                } => {
                    self.sync_headless(&event.session_id, &window_label);
                    self.sync_result(app, &event.session_id, &window_label);
                }
                UiEvent::Dictionary {
                    snapshot,
                    window_label,
                } => {
                    self.sync_result(app, &snapshot.session_id, &window_label);
                }
                UiEvent::AudioReady {
                    session_id,
                    url,
                    result,
                } => {
                    if let Some(s) = self
                        .result_sessions
                        .iter_mut()
                        .find(|s| s.session_id == session_id && s.audio_key == url)
                    {
                        s.audio_status = result
                            .and_then(|bytes| platform::play_audio_bytes(&bytes))
                            .err();
                    }
                }
                UiEvent::TranslationSuggestions {
                    session_id,
                    request_id,
                    version,
                    result,
                } => {
                    if let Some(s) = self.result_sessions.iter_mut().find(|s| {
                        s.session_id == session_id
                            && s.suggestion_version == version
                            && s.snapshot
                                .as_ref()
                                .is_some_and(|x| x.request_id == request_id)
                    }) {
                        s.suggestions = result.unwrap_or_default();
                    }
                }
                UiEvent::EudicBooksLoaded { session_id, result } => {
                    if let Some(s) = self
                        .result_sessions
                        .iter_mut()
                        .find(|s| s.session_id == session_id)
                    {
                        s.eudic_loading = false;
                        match result {
                            Ok(books) => {
                                s.eudic_status = books.is_empty().then(|| "暂无生词本".into());
                                s.eudic_selected_book = books.first().map(|b| b.id.clone());
                                s.eudic_books = books;
                            }
                            Err(e) => s.eudic_status = Some(e),
                        }
                    }
                }
                UiEvent::EudicAdded { session_id, result } => {
                    if let Some(s) = self
                        .result_sessions
                        .iter_mut()
                        .find(|s| s.session_id == session_id)
                    {
                        s.eudic_loading = false;
                        let adding_book = s.adding_book.take();
                        if s.adding_generation.take()
                            == s.dictionary.as_ref().map(|d| d.query_generation)
                        {
                            match result {
                                Ok(()) => {
                                    if let Some(book_id) = adding_book {
                                        if !s.eudic_collected_books.contains(&book_id) {
                                            s.eudic_collected_books.push(book_id);
                                        }
                                    }
                                    s.eudic_status = None;
                                }
                                Err(e) => s.eudic_status = Some(e),
                            }
                        }
                    }
                }
                UiEvent::DraftProviderProbed {
                    sync,
                    started,
                    result,
                } => {
                    let f = &mut self.settings_ui.provider;
                    let slot = if sync { &mut f.syncing } else { &mut f.testing };
                    if *slot == Some(started) {
                        *slot = None;
                        let message = if !result.ok {
                            let msg = result.message.unwrap_or_else(|| "未知错误".into());
                            if sync {
                                format!("同步失败 · {msg}")
                            } else {
                                format!("连接失败 · {msg}")
                            }
                        } else if sync {
                            let count = result.models.len();
                            for model in result.models {
                                if !f.models.iter().any(|(m, _)| m.id == model.id) {
                                    f.models.push((model, true));
                                }
                            }
                            format!("已同步 {count} 个模型")
                        } else {
                            format!("连接成功 · {} ms", started.elapsed().as_millis())
                        };
                        f.probe_status = Some((result.ok, message));
                    }
                }
            }
        }
    }
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.fonts.is_none() {
            self.fonts = Some(ui.font_system().clone());
        }
        let current = ui.theme();
        if (current.font_size - self.public_settings.result.font_size as f32 * current.text_scale)
            .abs()
            > 0.01
        {
            let (light, dark) = theme::themes(&self.public_settings);
            ui.set_themes(light, dark);
        }
        self.theme = Some(ui.theme());
        let w = ui.window();
        if w == window_toolbar() {
            if ui.take_key(cpui::Key::Escape) {
                ui.request_close();
                return;
            }
            if self.toolbar.selection.is_none() {
                return;
            }
            platform::configure_floating_window(ui, false);
            if let Some((cx, cy)) = self.toolbar.anchor {
                platform::position_toolbar_at_cursor(ui, cx, cy);
            } else if !self.toolbar.centered_once
                && platform::position_window_at(ui, WindowPlacement::CenterOnPoint(None))
            {
                self.toolbar.centered_once = true;
            }
            ui::toolbar::show(ui, self);
            platform::sync_toolbar_native(ui, self.toolbar.ask_expanded);
            return;
        }
        ui.column().w_fill().h_fill().children(|ui| {
            if w == window_settings() {
                ui::settings::show(ui, self)
            } else if w == window_quick_ask() {
                platform::configure_floating_window(ui, false);
                ui::quick_ask::show(ui, self);
            } else if let Some(s) = self
                .result_sessions
                .iter_mut()
                .find(|s| window_result(&s.session_id) == w)
            {
                platform::configure_floating_window(ui, true);
                if let Some(placement) = s.initial_placement.take() {
                    if platform::position_window_at(ui, placement) {
                        s.last_known_size = ui.window_size();
                    } else {
                        s.initial_placement = Some(placement);
                    }
                }
                if let Some(size) = update_result_window(ui, s, &self.public_settings) {
                    match self.settings.update_result_last_size(size) {
                        Ok(next) => self.public_settings.result.last_size = next.result.last_size,
                        Err(e) => eprintln!("保存动作浮窗尺寸失败 {e}"),
                    }
                }
                if ui::result::show(ui, s, &self.actions, &self.sink, &self.public_settings) {
                    let notice = s.error.as_deref().and_then(ui::toolbar::notice);
                    self.open_settings_with_guidance(ui, Some("providers"), notice);
                }
            }
        });
    }
}
fn allows_selection_source(filter: &ApplicationFilterSettings, source: &SourceApplication) -> bool {
    let matches = || {
        filter.applications.iter().any(|a| {
            a.eq_ignore_ascii_case(&source.bundle_id) || a.eq_ignore_ascii_case(&source.name)
        })
    };
    match filter.mode {
        FilterMode::Default => true,
        FilterMode::Whitelist => matches(),
        FilterMode::Blacklist => !matches(),
    }
}

fn update_result_window(
    ui: &mut Ui<'_>,
    s: &mut ResultSessionState,
    settings: &PublicSettings,
) -> Option<WindowSize> {
    let now = Instant::now();
    let suppress_dismiss = s.pinned || s.file_dialog_open;
    if suppress_dismiss || settings.result.dismiss_mode != ResultDismissMode::PointerLeave {
        s.pointer_seen = false;
        s.pointer_left_at = None;
    }
    if suppress_dismiss || settings.result.dismiss_mode != ResultDismissMode::Blur {
        s.was_focused = false;
    }
    if !suppress_dismiss {
        match settings.result.dismiss_mode {
            ResultDismissMode::Blur => {
                if ui.window_focused() {
                    s.was_focused = true;
                } else if s.was_focused {
                    ui.request_close();
                }
            }
            ResultDismissMode::PointerLeave => {
                if ui.input().pointer.is_some() {
                    s.pointer_seen = true;
                    s.pointer_left_at = None;
                } else if s.pointer_seen {
                    let left = s.pointer_left_at.get_or_insert(now);
                    let remaining =
                        Duration::from_millis(350).saturating_sub(now.duration_since(*left));
                    if remaining.is_zero() {
                        ui.request_close();
                    } else {
                        ui.request_repaint_after(remaining);
                    }
                }
            }
            ResultDismissMode::Manual => {}
        }
    }
    if s.dictionary
        .as_ref()
        .is_some_and(|d| d.mode == "dictionary")
    {
        s.resize_pending_at = None;
        return None;
    }
    let size = ui.window_size();
    if size != s.last_known_size {
        s.last_known_size = size;
        s.resize_pending_at = Some(now);
    }
    if !settings.result.remember_size {
        s.resize_pending_at = None;
    }
    let remaining =
        Duration::from_millis(450).saturating_sub(now.duration_since(s.resize_pending_at?));
    if !remaining.is_zero() {
        ui.request_repaint_after(remaining);
        return None;
    }
    s.resize_pending_at = None;
    Some(WindowSize {
        width: size.0.into(),
        height: size.1.into(),
    })
}

pub(crate) fn demo_selection() -> SelectionEvent {
    use popper_core::selection::{
        SelectionDirection, SelectionMethod, SelectionMouse, SelectionPayload, SelectionPoint,
        SelectionTrigger, SourceApplication,
    };
    let (x, y) = platform::current_cursor_position().unwrap_or_default();
    SelectionEvent::Selection(SelectionPayload {
        text: "Popper · 示例选中文本".into(),
        source_app: SourceApplication {
            bundle_id: crate::desktop::ID.into(),
            name: "Popper".into(),
        },
        bounds: None,
        start_top: None,
        start_bottom: None,
        end_top: None,
        end_bottom: None,
        mouse: SelectionMouse {
            start: None,
            end: None,
            current: SelectionPoint { x, y },
        },
        direction: SelectionDirection::Unknown,
        is_fullscreen: false,
        method: SelectionMethod::Accessibility,
        trigger: SelectionTrigger::Manual,
        timestamp_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
    })
}
