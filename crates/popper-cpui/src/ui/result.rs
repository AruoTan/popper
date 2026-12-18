use crate::{
    attachments::{SelectedAttachment, format_size, read_attachments_from_paths},
    bridge::{CpuiActionSink, UiEvent},
    markdown, platform,
    theme::{self, PillTone},
};
use base64::Engine;
use cpui::{FileDialog, IconName, Shortcut, Ui};
use popper_core::{
    action_sink::ActionEventSink,
    actions::{ActionService, ChatRole, ConversationTurn},
    dictionary::{DictionarySnapshot, Suggestion},
    eudic::StudyBook,
    models::{
        ActionSnapshot, ActionSnapshotStatus, ProviderKind, PublicSettings,
        TranslationLanguage as Lang, is_local_dsh_url,
    },
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct ResultSessionState {
    pub session_id: String,
    pub window_label: String,
    pub action_id: String,
    pub action_name: String,
    pub source_text: String,
    pub pinned: bool,
    pub was_focused: bool,
    pub pointer_seen: bool,
    pub pointer_left_at: Option<Instant>,
    pub last_known_size: (f32, f32),
    pub resize_pending_at: Option<Instant>,
    pub snapshot: Option<ActionSnapshot>,
    pub conversation: Vec<ConversationTurn>,
    pub thinking_open: bool,
    pub selected_provider_id: Option<String>,
    pub selected_model_id: Option<String>,
    pub target_language: Option<Lang>,
    pub dictionary: Option<DictionarySnapshot>,
    pub dictionary_query_input: String,
    pub suggestions: Vec<Suggestion>,
    pub suggestion_version: u64,
    pub eudic_books: Vec<StudyBook>,
    pub eudic_selected_book: Option<String>,
    pub eudic_status: Option<String>,
    pub eudic_loading: bool,
    pub eudic_enabled: bool,
    pub audio_status: Option<String>,
    pub audio_key: String,
    pub follow_up: String,
    pub follow_up_attachments: Vec<SelectedAttachment>,
    pub error: Option<String>,
    pub copied_feedback_until: Option<Instant>,
    pub suggesting_query: bool,
    pub adding_generation: Option<u64>,
}
pub fn target(text: &str, settings: &PublicSettings) -> Lang {
    use Lang::*;
    let has = |a, b| text.chars().any(|c| (a..=b).contains(&c));
    let src = if has('぀', 'ヿ') {
        JaJp
    } else if has('가', '\u{d7af}') || has('\u{1100}', '\u{11ff}') {
        KoKr
    } else if has('㐀', '\u{4dbf}') || has('一', '鿿') || has('\u{f900}', '\u{faff}') {
        ZhCn
    } else if has('Ѐ', 'ӿ') {
        RuRu
    } else {
        EnUs
    };
    let pair = &settings.translate;
    if src == pair.primary_language {
        pair.alternate_language
    } else if src == pair.alternate_language {
        pair.primary_language
    } else if src == ZhCn {
        EnUs
    } else {
        ZhCn
    }
}
impl ResultSessionState {
    pub fn sync(&mut self, a: &ActionService) {
        if let Some(snapshot) = a.get_snapshot(&self.session_id) {
            if self
                .snapshot
                .as_ref()
                .is_none_or(|x| x.request_id != snapshot.request_id)
            {
                self.invalidate();
                self.thinking_open = false;
            }
            if snapshot.error_message.is_some()
                || self.snapshot.as_ref().is_none_or(|old| {
                    old.request_id != snapshot.request_id || old.status != snapshot.status
                })
            {
                self.error = snapshot.error_message.clone();
            }
            self.snapshot = Some(snapshot);
        }
        if let Some(route) = a.session_route(&self.session_id) {
            (self.selected_provider_id, self.selected_model_id) = (Some(route.0), Some(route.1));
        }
        if let Some(d) = a.dictionary_snapshot(&self.session_id) {
            if d.mode == "ai" {
                self.audio_key.clear();
                self.audio_status = None;
            }
            if self
                .dictionary
                .as_ref()
                .is_none_or(|old| old.query_generation != d.query_generation)
            {
                self.dictionary_query_input = d.query.clone();
                self.audio_key.clear();
                self.audio_status = None;
                self.eudic_status = None;
                self.invalidate();
                if d.mode == "dictionary" {
                    self.conversation.clear();
                    self.source_text = d.query.clone();
                }
            }
            self.dictionary = Some(d)
        }
    }
    fn invalidate(&mut self) {
        self.suggestion_version += 1;
        self.suggestions.clear();
    }
    fn suggest(&mut self, a: &ActionService, sink: &CpuiActionSink, query: bool) {
        self.invalidate();
        self.suggesting_query = query;
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let request_id = snapshot.request_id.clone();
        let version = self.suggestion_version;
        let text = if query {
            &self.dictionary_query_input
        } else {
            &self.follow_up
        }
        .clone();
        let session_id = self.session_id.clone();
        let service = a.clone();
        let tx = sink.clone();
        sink.spawn(async move {
            let result = service
                .translation_input_suggestions(&session_id, &request_id, version, &text)
                .await;
            tx.send(UiEvent::TranslationSuggestions {
                session_id,
                request_id,
                version,
                result,
            });
        });
    }
    fn retry(
        &mut self,
        a: &ActionService,
        sink: &CpuiActionSink,
        route: Option<(String, String)>,
        lang: Option<Lang>,
    ) {
        let (p, m) = route.unzip();
        // Supplying a target rebuilds the translation prompt instead of replaying the last turn.
        let change_language = self.action_id == "translate" && lang != self.target_language;
        match a.retry_with_options(
            sink,
            &self.session_id,
            lang.filter(|_| change_language),
            p.clone(),
            m.clone(),
        ) {
            Ok(_) => {
                if let (Some(p), Some(m)) = (p, m) {
                    self.selected_provider_id = Some(p);
                    self.selected_model_id = Some(m);
                }
                if change_language {
                    self.conversation.clear();
                }
                self.target_language = lang;
                self.sync(a)
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    fn lookup(&mut self, a: &ActionService, sink: &CpuiActionSink, word: &str) {
        match a.query_dictionary(sink, &self.session_id, word) {
            Ok(_) => self.sync(a),
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    fn submit(&mut self, a: &ActionService, sink: &CpuiActionSink) {
        let text = self.follow_up.trim().to_owned();
        let attachments: Vec<_> = self
            .follow_up_attachments
            .iter()
            .map(|x| x.payload.clone())
            .collect();
        let result = if self.action_id == "translate" {
            a.submit_translation(sink, &self.session_id, &text, attachments.clone())
                .map(|_| {
                    a.dictionary_snapshot(&self.session_id)
                        .is_some_and(|d| d.mode == "dictionary")
                })
        } else {
            a.continue_with_attachments(sink, &self.session_id, &text, attachments.clone())
                .map(|_| false)
        };
        match result {
            Err(e) => self.error = Some(e.to_string()),
            Ok(dict) => {
                if !dict {
                    if let Some(x) = &self.snapshot
                        && !x.content.is_empty()
                    {
                        self.conversation.push(ConversationTurn {
                            role: ChatRole::Assistant,
                            content: x.content.clone(),
                            attachments: vec![],
                        });
                    }
                    self.conversation.push(ConversationTurn {
                        role: ChatRole::User,
                        content: text,
                        attachments,
                    });
                }
                self.follow_up.clear();
                self.follow_up_attachments.clear();
                self.invalidate();
                self.sync(a)
            }
        }
    }
    fn eudic(
        &mut self,
        ui: &mut Ui<'_>,
        a: &ActionService,
        sink: &CpuiActionSink,
        generation: u64,
    ) {
        if !self.eudic_enabled {
            return;
        }
        ui.separator();
        let session_id = self.session_id.clone();
        let tx = sink.clone();
        let service = a.clone();
        if self.eudic_loading {
            ui.spinner();
        } else if self.eudic_books.is_empty() {
            if self.eudic_status.is_none() || ui.button("重新加载欧路生词本").clicked() {
                self.eudic_loading = true;
                sink.spawn(async move {
                    let result = service.eudic_books(&session_id).await;
                    tx.send(UiEvent::EudicBooksLoaded { session_id, result });
                });
            }
        } else {
            ui.row().w_fill().gap(5).children(|ui| {
                ui.text("欧路生词本").muted();
                let options = self
                    .eudic_books
                    .iter()
                    .map(|x| (x.id.clone(), &x.name))
                    .collect::<Vec<_>>();
                let Some(mut category) = self.eudic_selected_book.clone() else {
                    return;
                };
                ui.select(&mut category, &options).small().w_fill();
                self.eudic_selected_book = Some(category.clone());
                if ui.button("收藏到欧路").small().clicked() {
                    self.eudic_loading = true;
                    self.adding_generation = Some(generation);
                    self.eudic_status = None;
                    sink.spawn(async move {
                        let result = service.eudic_add(&session_id, generation, &category).await;
                        tx.send(UiEvent::EudicAdded { session_id, result });
                    });
                }
            });
        }
        if let Some(msg) = &self.eudic_status {
            ui.text(msg).muted();
        }
    }
    fn dictionary_panel(
        &mut self,
        ui: &mut Ui<'_>,
        a: &ActionService,
        sink: &CpuiActionSink,
        d: &DictionarySnapshot,
    ) {
        let before = self.dictionary_query_input.clone();
        let submit = ui.row().w_fill().gap(6).children(|ui| {
            let enter = ui
                .text_input(&mut self.dictionary_query_input)
                .w_fill()
                .submitted();
            ui.button("查词").small().clicked() || enter
        });
        if submit {
            self.lookup(a, sink, &self.dictionary_query_input.clone());
            return;
        }
        if before != self.dictionary_query_input {
            self.suggest(a, sink, true);
        }
        let items = if self.dictionary_query_input == d.query {
            &d.suggestions
        } else if self.suggesting_query {
            &self.suggestions
        } else {
            &d.suggestions
        };
        if let Some(word) = suggestions(ui, items) {
            self.lookup(a, sink, &word);
            return;
        }
        match d.status.as_str() {
            "loading" => {
                ui.text("正在查询…").muted();
            }
            "missing" => {
                ui.text("没有找到词典释义").muted();
            }
            "cancelled" => {
                ui.text("查询已停止").muted();
            }
            _ => {}
        }
        if let Some(msg) = d.error.as_ref().or(d.suggestion_error.as_ref()) {
            ui.text(msg);
        }
        if let Some(entry) = &d.entry {
            let p = theme::palette(ui);
            let accent_color = ui.theme().accent;
            ui.card()
                .bg_surface()
                .bordered()
                .shadow_sm()
                .w_fill()
                .p(14)
                .gap(10)
                .children(|ui| {
                    ui.flow().w_fill().gap(6).children(|ui| {
                        ui.title(&entry.word);
                        for tag in &entry.tags {
                            theme::pill(ui, tag, PillTone::Accent);
                        }
                    });
                    ui.flow().w_fill().gap(6).children(|ui| {
                        for (accent, label, phone) in
                            [(1, "英", &entry.uk_phone), (2, "美", &entry.us_phone)]
                        {
                            let Some(phone) = phone
                                .as_deref()
                                .map(|p| p.trim().trim_matches('/').trim())
                                .filter(|p| !p.is_empty())
                            else {
                                continue;
                            };
                            if ui
                                .row()
                                .rounded_md()
                                .bordered()
                                .hover(|s| s.bg(p.accent_soft).border(1., accent_color))
                                .children(|ui| {
                                    ui.button(format!("{label} /{phone}/"))
                                        .small()
                                        .ghost()
                                        .icon(IconName::Volume)
                                        .clicked()
                                })
                            {
                                let session_id = self.session_id.clone();
                                let tx = sink.clone();
                                let service = a.clone();
                                let url = uuid::Uuid::new_v4().to_string();
                                self.audio_key = url.clone();
                                self.audio_status = Some("正在加载发音…".into());
                                sink.spawn(async move {
                                    let result = service
                                        .dictionary_audio(&session_id, accent)
                                        .await
                                        .and_then(|data| {
                                            let (meta, encoded) = data
                                                .split_once(',')
                                                .filter(|(m, _)| m.starts_with("data:audio/"))
                                                .ok_or("无效的音频数据")?;
                                            if !meta.ends_with(";base64") {
                                                return Err("无效的音频格式".into());
                                            }
                                            base64::engine::general_purpose::STANDARD
                                                .decode(encoded)
                                                .map_err(|e| e.to_string())
                                        });
                                    tx.send(UiEvent::AudioReady {
                                        session_id,
                                        url,
                                        result,
                                    });
                                });
                            }
                        }
                    });
                    if let Some(msg) = &self.audio_status {
                        ui.text(msg).muted();
                    }
                    for def in &entry.definitions {
                        ui.text(def).w_fill().selectable();
                    }
                    if !entry.forms.is_empty() {
                        ui.flow().w_fill().gap(6).children(|ui| {
                            for f in &entry.forms {
                                ui.row()
                                    .bg(p.inset_bg)
                                    .rounded_sm()
                                    .px(8)
                                    .py(4)
                                    .children(|ui| {
                                        ui.text(format!("{}  {}", f.name, f.value))
                                            .muted()
                                            .selectable();
                                    });
                            }
                        });
                    }
                    self.eudic(ui, a, sink, d.query_generation);
                    for ex in &entry.examples {
                        ui.row()
                            .w_fill()
                            .p(8)
                            .rounded_md()
                            .bg(p.header_bg)
                            .gap(8)
                            .children(|ui| {
                                ui.column()
                                    .w(3)
                                    .h_fill()
                                    .bg(p.accent_border)
                                    .children(|_| {});
                                ui.column().w_fill().gap(3).children(|ui| {
                                    ui.text(&ex.text).w_fill().selectable();
                                    ui.text(&ex.translation).muted().w_fill().selectable();
                                });
                            });
                    }
                });
        }
        if ui.button("改用 AI 翻译").outline().small().clicked() {
            self.retry(a, sink, None, self.target_language)
        }
    }
}
fn suggestions(ui: &mut Ui<'_>, items: &[Suggestion]) -> Option<String> {
    let mut selected = None;
    if !items.is_empty() {
        ui.flow().w_fill().gap(3).children(|ui| {
            for x in items.iter().take(6) {
                if ui
                    .button(&x.word)
                    .small()
                    .outline()
                    .tooltip(&x.explanation)
                    .clicked()
                {
                    selected = Some(x.word.clone());
                }
            }
        });
    }
    selected
}
fn icon(ui: &mut Ui<'_>, name: IconName, label: &str) -> bool {
    ui.button("")
        .icon(name)
        .icon_only()
        .small()
        .ghost()
        .tooltip(label)
        .clicked()
}
fn preview(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

pub fn show(
    ui: &mut Ui<'_>,
    s: &mut ResultSessionState,
    a: &ActionService,
    sink: &CpuiActionSink,
    settings: &PublicSettings,
) -> bool {
    ui.column().w_fill().h_fill().p(6).children(|ui| {
        ui.column()
            .w_fill()
            .h_fill()
            .bg_surface()
            .bordered()
            .rounded_lg()
            .shadow_md()
            .gap(0)
            .children(|ui| result_card(ui, s, a, sink, settings))
    })
}
fn answer(ui: &mut Ui<'_>, content: &str) {
    if !content.is_empty() {
        ui.card()
            .w_fill()
            .bg_surface()
            .bordered()
            .shadow_sm()
            .p(12)
            .gap(8)
            .children(|ui| markdown::render_markdown(ui, content));
    }
}
fn result_card(
    ui: &mut Ui<'_>,
    s: &mut ResultSessionState,
    a: &ActionService,
    sink: &CpuiActionSink,
    settings: &PublicSettings,
) -> bool {
    use IconName::*;
    use Lang::*;
    let translate = s.action_id == "translate";
    let running = s
        .snapshot
        .as_ref()
        .is_some_and(|x| x.status == ActionSnapshotStatus::Running)
        || s.dictionary
            .as_ref()
            .is_some_and(|d| d.status == "loading" && d.mode == "dictionary");
    let mut open = false;
    let mut retry = false;
    let p = theme::palette(ui);
    let accent = ui.theme().accent;
    let danger = ui.theme().danger;
    let width = ui.available_width();
    ui.row()
        .w_fill()
        .bg(p.header_bg)
        .px(12)
        .py(7)
        .gap(6)
        .drag_window()
        .children(|ui| {
            let action_icon = settings
                .actions
                .iter()
                .find(|item| item.id == s.action_id)
                .map(|item| item.icon.as_str())
                .unwrap_or(if translate { "languages" } else { "sparkles" });
            theme::icon_well(ui, super::icons::action(action_icon), PillTone::Accent, 28.);
            ui.text(&s.action_name)
                .font_weight(cpui::FontWeight::BOLD)
                .tooltip(&s.source_text);
            if running {
                ui.spinner();
            }
            let mut options = vec![];
            let current = s
                .selected_provider_id
                .clone()
                .zip(s.selected_model_id.clone())
                .unwrap_or_default();
            for p in &settings.providers {
                if !p.enabled
                    || !(p.key_configured
                        || p.kind == ProviderKind::Dsh && is_local_dsh_url(&p.base_url))
                {
                    continue;
                }
                for m in &p.models {
                    options.push((
                        (p.id.clone(), m.id.clone()),
                        format!(
                            "{} · {}",
                            if m.name.is_empty() { &m.id } else { &m.name },
                            p.name
                        ),
                    ));
                }
            }
            if !options.iter().any(|(k, _)| k == &current) {
                options.insert(0, (current.clone(), "选择模型".into()));
            }
            let mut route = current;
            let reserved = if translate { 338.0 } else { 274.0 };
            let route_changed = ui
                .select(&mut route, &options)
                .small()
                .w((width - reserved).clamp(84.0, 180.0))
                .changed();
            let mut lang = s.target_language.unwrap_or(ZhCn);
            let lang_changed = translate
                && ui
                    .select(
                        &mut lang,
                        &[
                            (ZhCn, "中文"),
                            (EnUs, "英语"),
                            (JaJp, "日语"),
                            (KoKr, "韩语"),
                            (RuRu, "俄语"),
                            (DeDe, "德语"),
                            (FrFr, "法语"),
                        ],
                    )
                    .small()
                    .w(80)
                    .changed();
            if route_changed || lang_changed {
                let target = if lang_changed {
                    Some(lang)
                } else {
                    s.target_language
                };
                s.retry(a, sink, route_changed.then_some(route), target);
            }
            ui.spacer();
            if ui
                .row()
                .rounded_sm()
                .when(s.pinned, |r| {
                    r.bg(p.accent_soft)
                        .border(1., p.accent_border)
                        .text_color(accent)
                })
                .children(|ui| {
                    let pin = ui.button("").icon(Pin).icon_only().small();
                    if s.pinned {
                        pin.link().tooltip("取消置顶").clicked()
                    } else {
                        pin.ghost().tooltip("置顶窗口").clicked()
                    }
                })
            {
                s.pinned = !s.pinned;
                ui.set_always_on_top(s.pinned);
            }
            let copied = s.copied_feedback_until.is_some_and(|t| t > Instant::now());
            if icon(
                ui,
                if copied { Check } else { Copy },
                if copied { "已复制" } else { "复制回答" },
            ) {
                let defs = s
                    .dictionary
                    .as_ref()
                    .filter(|d| d.mode == "dictionary")
                    .and_then(|d| d.entry.as_ref())
                    .map(|x| x.definitions.join("\n"));
                let text = defs
                    .as_deref()
                    .or_else(|| {
                        s.snapshot
                            .as_ref()
                            .map(|x| x.content.as_str())
                            .filter(|x| !x.is_empty())
                    })
                    .or_else(|| {
                        s.conversation
                            .iter()
                            .rev()
                            .find(|x| x.role == ChatRole::Assistant)
                            .map(|x| x.content.as_str())
                    });
                if let Some(text) = text {
                    match platform::copy_to_clipboard(Some(ui), text) {
                        Ok(()) => {
                            let delay = Duration::from_millis(1400);
                            s.copied_feedback_until = Some(Instant::now() + delay);
                            ui.request_repaint();
                            ui.request_repaint_after(delay);
                        }
                        Err(e) => s.error = Some(e),
                    }
                }
            }
            if running {
                if icon(ui, Stop, "停止")
                    && let Err(e) = a.cancel(sink, &s.session_id)
                {
                    s.error = Some(e.to_string())
                }
            } else {
                retry = icon(ui, Refresh, "重试");
            }
            open = icon(ui, Settings, "设置");
            if icon(ui, Close, "关闭") {
                ui.request_close();
            }
        });
    ui.separator();
    ui.scroll()
        .bg(p.canvas_bg)
        .w_fill()
        .h_fill()
        .when(
            !s.dictionary
                .as_ref()
                .is_some_and(|d| d.mode == "dictionary"),
            |area| area.stick_to_end(),
        )
        .children(|ui| {
            ui.column().w_fill().px(16).py(14).gap(12).children(|ui| {
                if let Some(d) = s
                    .dictionary
                    .as_ref()
                    .filter(|d| d.mode == "dictionary")
                    .cloned()
                {
                    s.dictionary_panel(ui, a, sink, &d);
                } else {
                    if !s.source_text.is_empty() {
                        ui.row()
                            .w_fill()
                            .bg_surface()
                            .bordered()
                            .rounded_md()
                            .px(10)
                            .py(7)
                            .gap(9)
                            .children(|ui| {
                                ui.column()
                                    .w(3)
                                    .h_fill()
                                    .rounded_full()
                                    .bg(accent)
                                    .children(|_| {});
                                ui.column().w_fill().gap(5).children(|ui| {
                                    theme::pill(ui, "原文", PillTone::Accent);
                                    ui.text(preview(&s.source_text, 200)).w_fill().selectable();
                                });
                            });
                    }
                    for turn in &s.conversation {
                        match turn.role {
                            ChatRole::User => {
                                ui.column()
                                    .w_fill()
                                    .rounded(12)
                                    .px(12)
                                    .py(8)
                                    .gap(4)
                                    .bg(p.user_bubble_bg)
                                    .border(1., p.user_bubble_border)
                                    .children(|ui| {
                                        if !turn.content.is_empty() {
                                            ui.text(&turn.content).w_fill().selectable();
                                        }
                                        if !turn.attachments.is_empty() {
                                            ui.flow().w_fill().gap(4).children(|ui| {
                                                for file in &turn.attachments {
                                                    ui.badge(preview(&file.name, 22))
                                                        .tooltip(&file.name);
                                                }
                                            });
                                        }
                                    });
                            }
                            ChatRole::Assistant => answer(ui, &turn.content),
                            ChatRole::System => {}
                        }
                    }
                    if let Some(x) = &s.snapshot {
                        if !x.thinking_content.is_empty() {
                            ui.row()
                                .w_fill()
                                .bg(p.accent_soft)
                                .gap(6)
                                .rounded_md()
                                .px(10)
                                .py(6)
                                .children(|ui| {
                                    ui.icon(Lightbulb).text_color(accent);
                                    ui.column().w_fill().children(|ui| {
                                        ui.collapsible(if running {
                                            "正在思考…"
                                        } else {
                                            "思考过程"
                                        })
                                        .open(&mut s.thinking_open)
                                        .children(|ui| {
                                            markdown::render_markdown(ui, &x.thinking_content)
                                        });
                                    });
                                });
                        } else if running && x.content.is_empty() {
                            ui.text("正在生成回答…").muted();
                        }
                        answer(ui, &x.content);
                        if let Some(n) = &x.generation_notice {
                            ui.column()
                                .w_fill()
                                .bg_muted()
                                .rounded_md()
                                .px(10)
                                .py(6)
                                .children(|ui| {
                                    ui.text(&n.message).w_fill().muted();
                                });
                        }
                    }
                }
                if let Some(err) = &s.error {
                    ui.column()
                        .w_fill()
                        .bg(danger.alpha(0.16))
                        .rounded_md()
                        .p(8)
                        .children(|ui| {
                            ui.row().w_fill().gap(6).children(|ui| {
                                ui.icon(Warning);
                                ui.text(err).w_fill().selectable();
                            });
                            ui.row().gap(6).children(|ui| {
                                retry |= ui.button("重试").small().disabled(running).clicked();
                                open |= ui.button("打开设置").small().outline().clicked();
                            });
                        });
                }
            });
        });
    if retry {
        if let Some(d) = s.dictionary.as_ref().filter(|d| d.mode == "dictionary") {
            s.lookup(a, sink, &d.query.clone())
        } else {
            s.retry(a, sink, None, s.target_language)
        }
    }
    ui.separator();
    ui.column()
        .bg_surface()
        .w_fill()
        .px(12)
        .py(10)
        .gap(6)
        .children(|ui| composer(ui, s, a, sink, running));
    open
}
fn composer(
    ui: &mut Ui<'_>,
    s: &mut ResultSessionState,
    a: &ActionService,
    sink: &CpuiActionSink,
    running: bool,
) {
    use IconName::*;
    let translate = s.action_id == "translate";
    let picker = format!("result-{}", s.session_id);
    let paths = ui
        .file_dialog_result(&picker)
        .unwrap_or_default()
        .iter()
        .chain(ui.dropped_files())
        .cloned()
        .collect::<Vec<_>>();
    if !paths.is_empty() {
        match read_attachments_from_paths(&s.follow_up_attachments, &paths) {
            Ok(files) => {
                s.follow_up_attachments = files;
                s.invalidate()
            }
            Err(e) => s.error = Some(e),
        }
    }
    let mut send = false;
    if !s.suggesting_query
        && let Some(word) = suggestions(ui, &s.suggestions)
    {
        s.follow_up = word;
        send = true;
    }
    if !s.follow_up_attachments.is_empty() {
        let mut remove = None;
        ui.flow().w_fill().gap(5).children(|ui| {
            for (i, file) in s.follow_up_attachments.iter().enumerate() {
                ui.row()
                    .bg_muted()
                    .rounded_md()
                    .px(6)
                    .py(3)
                    .gap(4)
                    .children(|ui| {
                        if let Some(img) = &file.preview {
                            ui.image(img).w(24).h(24);
                        } else {
                            ui.icon(Paperclip);
                        }
                        ui.text(&file.payload.name)
                            .w(100)
                            .truncate()
                            .tooltip(&file.payload.name);
                        ui.text(format_size(file.size)).muted();
                        if icon(ui, Close, "移除附件") {
                            remove = Some(i);
                        }
                    });
            }
        });
        if let Some(i) = remove {
            s.follow_up_attachments.remove(i);
        }
    }
    let old = s.follow_up.clone();
    ui.key("follow-up-input", |ui| {
        ui.row().w_fill().gap(6).children(|ui| {
            if icon(ui, Paperclip, "添加附件") {
                ui.show_file_dialog(&picker, FileDialog::open_files().title("选择附件"));
            }
            // Consume Enter before the multiline editor handles it, only for this editor.
            let previous = ui.local("composer-response", || None::<cpui::Response>);
            if previous.is_some_and(|response| response.focused())
                && !ui.input().shift
                && ui.input().preedit.is_empty()
            {
                let command = ui.shortcut_pressed(Shortcut::command(cpui::Key::Enter));
                if command
                    || previous
                        .is_some_and(|response| ui.key_pressed_on(&response, cpui::Key::Enter))
                {
                    ui.take_key(cpui::Key::Enter);
                    send = true;
                }
            }
            let accent = ui.theme().accent;
            let p = theme::palette(ui);
            let response = ui
                .column()
                .w_fill()
                .rounded_md()
                .bg(p.inset_bg)
                .bordered()
                .focus_within(|s| s.border(1.5, accent))
                .px(9)
                .py(6)
                .children(|ui| {
                    ui.textarea(&mut s.follow_up)
                        .unframed()
                        .w_fill()
                        .h(40)
                        .placeholder(if translate {
                            "翻译或追问…"
                        } else {
                            "继续提问…"
                        })
                        .response()
                });
            ui.local_mut("composer-response", || None, |last| *last = Some(response));
            let enabled =
                !running && (!s.follow_up.trim().is_empty() || !s.follow_up_attachments.is_empty());
            send |= ui
                .button("")
                .icon(Send)
                .icon_only()
                .small()
                .primary()
                .disabled(!enabled)
                .tooltip("Enter 发送 · Shift + Enter 换行")
                .clicked();
            if send && enabled {
                s.submit(a, sink)
            } else if translate && s.follow_up != old && s.follow_up_attachments.is_empty() {
                s.suggest(a, sink, false)
            }
        });
    });
}
