use crate::{
    attachments::{SelectedAttachment, format_size, read_attachments_from_paths},
    bridge::{CpuiActionSink, UiEvent},
    markdown, platform, theme,
};
use base64::Engine;
use cpui::{FileDialog, IconName, Shortcut, Ui};
use cpui_icon::{IconElementExt, IconUiExt, Lucide};
use popper_core::{
    action_sink::ActionEventSink,
    actions::{ActionService, ChatRole, ConversationTurn},
    dictionary::{DictionaryEntry, DictionarySnapshot, Suggestion},
    eudic::StudyBook,
    models::{
        ActionSnapshot, ActionSnapshotStatus, ProviderKind, PublicSettings,
        TranslationLanguage as Lang, is_local_dsh_url,
    },
};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct ReplyVersion {
    pub content: String,
    pub thinking_content: String,
    pub generation_notice: Option<String>,
    pub thinking_open: bool,
    pub thinking_duration: Option<Duration>,
}
#[derive(Clone)]
pub enum TranscriptItem {
    User {
        content: String,
        attachments: Vec<popper_core::quick_ask::Attachment>,
    },
    Assistant {
        versions: Vec<ReplyVersion>,
        active: usize,
    },
}

enum ReplyAction {
    None,
    StartEdit(usize),
    SaveEdit(usize),
    CancelEdit,
    Retry(usize),
    SwitchVersion(usize, isize),
    Copy(usize, String),
}

#[derive(Default)]
pub struct ResultSessionState {
    pub session_id: String,
    pub window_label: String,
    pub action_id: String,
    pub action_name: String,
    pub source_text: String,
    pub show_original: bool,
    pub original_button_hovered: bool,
    pub pinned: bool,
    pub file_dialog_open: bool,
    pub was_focused: bool,
    pub blur_at: Option<Instant>,
    pub pointer_seen: bool,
    pub pointer_left_at: Option<Instant>,
    pub initial_placement: Option<platform::WindowPlacement>,
    pub pending_window_open: bool,
    pub auto_sized_generation: Option<u64>,
    pub last_known_size: (f32, f32),
    pub resize_pending_at: Option<Instant>,
    pub snapshot: Option<ActionSnapshot>,
    pub transcript: Vec<TranscriptItem>,
    pub active_reply_slot: Option<usize>,
    pub committed_request_id: Option<String>,
    pub streaming_thinking_open: bool,
    pub suppress_auto_scroll: bool,
    pub thinking_started_at: Option<Instant>,
    pub thinking_elapsed: Option<Duration>,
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
    pub notice: Option<String>,
    pub copied_feedback: Option<(usize, Instant)>,
    pub copied_example: Option<(usize, Instant)>,
    pub pending_lang_switch: Option<Lang>,
    pub editing_reply: Option<usize>,
    pub editing_draft: String,
    pub suggesting_query: bool,
    pub suggestion_pressed: bool,
    pub eudic_collected_books: Vec<String>,
    pub adding_book: Option<String>,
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
    pub(crate) fn dictionary_loading_without_entry(&self) -> bool {
        self.dictionary
            .as_ref()
            .is_some_and(|d| d.mode == "dictionary" && d.status == "loading" && d.entry.is_none())
    }

    fn clear_edit(&mut self) {
        self.editing_reply = None;
        self.editing_draft.clear();
    }

    pub fn init_from_turns(&mut self, turns: Vec<ConversationTurn>) {
        self.transcript = turns
            .into_iter()
            .filter_map(|turn| {
                Some(match turn.role {
                    ChatRole::System => return None,
                    ChatRole::User => TranscriptItem::User {
                        content: turn.content,
                        attachments: turn.attachments,
                    },
                    ChatRole::Assistant => TranscriptItem::Assistant {
                        versions: vec![ReplyVersion {
                            content: turn.content,
                            ..Default::default()
                        }],
                        active: 0,
                    },
                })
            })
            .collect();
        if matches!(self.transcript.last(), Some(TranscriptItem::User { .. })) {
            self.push_reply();
        }
        if matches!(
            self.transcript.last(),
            Some(TranscriptItem::Assistant { versions, .. }) if !versions.is_empty()
        ) {
            self.committed_request_id = self.snapshot.as_ref().map(|x| x.request_id.clone());
        }
    }
    fn push_reply(&mut self) {
        self.active_reply_slot = Some(self.transcript.len());
        self.transcript.push(TranscriptItem::Assistant {
            versions: vec![],
            active: 0,
        });
    }
    fn assistant_index_of(&self, slot: usize) -> usize {
        self.transcript[..slot]
            .iter()
            .filter(|item| matches!(item, TranscriptItem::Assistant { .. }))
            .count()
    }
    fn last_assistant_slot(&self) -> Option<usize> {
        self.transcript
            .iter()
            .rposition(|item| matches!(item, TranscriptItem::Assistant { .. }))
    }
    fn active_reply_content(&self, slot: usize) -> &str {
        match &self.transcript[slot] {
            TranscriptItem::Assistant { versions, active } => {
                versions.get(*active).map_or("", |v| v.content.as_str())
            }
            _ => "",
        }
    }
    fn retry_slot(&mut self, a: &ActionService, sink: &CpuiActionSink, slot: usize) {
        match a.retry_assistant_turn(sink, &self.session_id, self.assistant_index_of(slot)) {
            Ok(_) => {
                self.active_reply_slot = Some(slot);
                self.suppress_auto_scroll = false;
                self.streaming_thinking_open = false;
                self.thinking_started_at = None;
                self.thinking_elapsed = None;
                self.error = None;
                self.clear_edit();
                self.sync(a)
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    pub fn sync(&mut self, a: &ActionService) {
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
                .is_none_or(|old| old.query_generation != d.query_generation || old.mode != d.mode)
            {
                self.dictionary_query_input = d.query.clone();
                self.audio_key.clear();
                self.audio_status = None;
                self.eudic_status = None;
                self.eudic_collected_books.clear();
                self.adding_book = None;
                self.invalidate();
                if d.mode == "dictionary" {
                    self.transcript.clear();
                    self.active_reply_slot = None;
                    self.committed_request_id = None;
                    self.thinking_started_at = None;
                    self.thinking_elapsed = None;
                    self.clear_edit();
                    self.source_text = d.query.clone();
                }
            }
            self.dictionary = Some(d)
        }
        if let Some(snapshot) = a.get_snapshot(&self.session_id) {
            if self
                .snapshot
                .as_ref()
                .is_none_or(|x| x.request_id != snapshot.request_id)
            {
                self.invalidate();
                self.copied_feedback = None;
                self.clear_edit();
                self.suppress_auto_scroll = false;
                self.streaming_thinking_open = false;
                self.thinking_started_at = None;
                self.thinking_elapsed = None;
            }
            if snapshot.error_message.is_some()
                || self.snapshot.as_ref().is_none_or(|old| {
                    old.request_id != snapshot.request_id || old.status != snapshot.status
                })
            {
                self.error = snapshot.error_message.clone();
            }

            if !self
                .dictionary
                .as_ref()
                .is_some_and(|d| d.mode == "dictionary")
            {
                if !snapshot.thinking_content.is_empty() && self.thinking_started_at.is_none() {
                    self.thinking_started_at = Some(Instant::now());
                }
                if self.thinking_elapsed.is_none()
                    && let Some(started) = self.thinking_started_at
                    && (!snapshot.content.is_empty()
                        || snapshot.status != ActionSnapshotStatus::Running)
                {
                    self.thinking_elapsed = Some(started.elapsed().max(Duration::from_millis(100)));
                }
                if self.last_assistant_slot().is_none() {
                    self.push_reply();
                }
                if self.committed_request_id.as_deref() != Some(snapshot.request_id.as_str())
                    && snapshot.status != ActionSnapshotStatus::Running
                {
                    if snapshot.status == ActionSnapshotStatus::Completed
                        && let Some(slot) = self
                            .active_reply_slot
                            .or_else(|| self.last_assistant_slot())
                        && let TranscriptItem::Assistant { versions, active } =
                            &mut self.transcript[slot]
                    {
                        versions.push(ReplyVersion {
                            content: snapshot.content.clone(),
                            thinking_content: snapshot.thinking_content.clone(),
                            generation_notice: snapshot
                                .generation_notice
                                .as_ref()
                                .map(|n| n.message.clone()),
                            thinking_open: self.streaming_thinking_open,
                            thinking_duration: self.thinking_elapsed,
                        });
                        *active = versions.len() - 1;
                    }
                    self.committed_request_id = Some(snapshot.request_id.clone());
                    self.active_reply_slot = None;
                }
            }
            self.snapshot = Some(snapshot);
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
                self.clear_edit();
                if let (Some(p), Some(m)) = (p, m) {
                    self.selected_provider_id = Some(p);
                    self.selected_model_id = Some(m);
                }
                if change_language {
                    self.transcript.clear();
                }
                self.suppress_auto_scroll = false;
                self.active_reply_slot = self.last_assistant_slot();
                if self.active_reply_slot.is_none() {
                    self.push_reply();
                }
                self.target_language = lang;
                self.thinking_started_at = None;
                self.thinking_elapsed = None;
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
                self.suppress_auto_scroll = false;
                self.clear_edit();
                if !dict {
                    self.transcript.push(TranscriptItem::User {
                        content: text,
                        attachments,
                    });
                    self.push_reply();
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
        let session_id = self.session_id.clone();
        let tx = sink.clone();
        let service = a.clone();
        if self.eudic_books.is_empty() {
            if self.eudic_loading {
                ui.row().w(96).h(28).center().children(|ui| {
                    ui.spinner().size(14);
                });
            } else if self.eudic_status.is_none()
                || dictionary_button(ui, Lucide::BookOpen, "加载生词本")
            {
                self.eudic_loading = true;
                sink.spawn(async move {
                    let result = service.eudic_books(&session_id).await;
                    tx.send(UiEvent::EudicBooksLoaded { session_id, result });
                });
            }
        } else {
            let options = self
                .eudic_books
                .iter()
                .map(|x| (x.id.clone(), &x.name))
                .collect::<Vec<_>>();
            let Some(mut category) = self.eudic_selected_book.clone() else {
                return;
            };
            let p = theme::palette(ui);
            let star_color = ui.theme().warning;
            let mut add = false;
            ui.row().items_center().gap(4).children(|ui| {
                eudic_book_select(ui, &self.session_id, &mut category, &options);
                let slot = ui.row().size(28, 28).center().rounded_md();
                if self.eudic_loading {
                    slot.children(|ui| {
                        ui.spinner().size(14);
                    });
                    return;
                }
                let collected = self.eudic_collected_books.contains(&category);
                let (_, response) = slot
                    .hover(|s| s.bg(p.accent_soft))
                    .children_with_response(|ui| {
                        if collected {
                            ui.lucide(Lucide::Star)
                                .size(15)
                                .color(star_color)
                                .fill(star_color);
                        } else {
                            ui.lucide(Lucide::Star).size(15);
                        }
                    });
                ui.tooltip(
                    &response,
                    if collected {
                        "已加入该生词本"
                    } else {
                        "加入生词本"
                    },
                );
                add = response.clicked() && !collected;
            });
            self.eudic_selected_book = Some(category.clone());
            if add {
                self.eudic_loading = true;
                self.adding_generation = Some(generation);
                self.adding_book = Some(category.clone());
                self.eudic_status = None;
                sink.spawn(async move {
                    let result = service.eudic_add(&session_id, generation, &category).await;
                    tx.send(UiEvent::EudicAdded { session_id, result });
                });
            }
        }
    }
    fn dictionary_actions(
        &mut self,
        ui: &mut Ui<'_>,
        a: &ActionService,
        sink: &CpuiActionSink,
        generation: u64,
    ) {
        ui.flow().w_fill().gap(5).children(|ui| {
            if dictionary_button(ui, Lucide::Sparkles, "改用 AI 翻译") {
                self.retry(a, sink, None, self.target_language);
            }
            self.eudic(ui, a, sink, generation);
        });
        if self.eudic_enabled
            && let Some(msg) = &self.eudic_status
        {
            ui.text(msg).muted().text_sm();
        }
    }
    fn dictionary_search(
        &mut self,
        ui: &mut Ui<'_>,
        a: &ActionService,
        sink: &CpuiActionSink,
        width: f32,
    ) -> Option<cpui::Rect> {
        let before = self.dictionary_query_input.clone();
        let p = theme::palette(ui);
        let t = ui.theme();
        let ((input, clicked), frame) = ui
            .row()
            .w(width)
            .h(30)
            .px(7)
            .gap(5)
            .items_center()
            .bg_surface()
            .rounded(8)
            .border(1., t.border)
            .hover(|s| s.border(1., t.border_strong))
            .focus_within(|s| s.border(1., t.accent))
            .children_with_response(|ui| {
                ui.icon(IconName::Search)
                    .size(14)
                    .text_color(t.muted_foreground);
                let input = theme::blinking_caret(ui, ("dict-query", &self.session_id), |ui| {
                    ui.text_input(&mut self.dictionary_query_input)
                        .placeholder("输入单词…")
                        .w_fill()
                        .unframed()
                        .response()
                });
                ui.column().w(1).h(16).bg(t.border).children(|_| {});
                let (_, button) = ui
                    .row()
                    .px(5)
                    .h(24)
                    .center()
                    .rounded_sm()
                    .hover(|s| s.bg(p.accent_soft))
                    .children_with_response(|ui| {
                        ui.text("查词").text_sm().text_color(t.accent);
                    });
                (input, button.clicked())
            });
        if !clicked {
            theme::focus_input(ui, &frame, &input);
        }
        let submit = clicked || (ui.input().preedit.is_empty() && input.submitted());
        if submit {
            ui.clear_focus();
            self.suggestion_pressed = false;
            self.lookup(a, sink, &self.dictionary_query_input.clone());
            return None;
        }
        if before != self.dictionary_query_input {
            self.suggest(a, sink, true);
        }
        let focused = ui.window_focused() && (input.focused() || (!clicked && frame.clicked()));
        // Keep the dropdown alive until release when a row takes focus.
        let visible = focused || self.suggestion_pressed;
        (visible && frame.rect().w > 0.).then(|| frame.rect())
    }
    fn dictionary_panel(
        &mut self,
        ui: &mut Ui<'_>,
        a: &ActionService,
        sink: &CpuiActionSink,
        d: &DictionarySnapshot,
        left: Option<f32>,
    ) {
        match d.status.as_str() {
            "loading" => {
                ui.row().items_center().gap(6).children(|ui| {
                    ui.spinner().size(15);
                    ui.text("正在查询…").muted();
                });
            }
            "missing" => {
                ui.row().items_center().gap(8).children(|ui| {
                    ui.text("没有找到词典释义").muted();
                    if ui.button("改用 AI 翻译").small().outline().clicked() {
                        self.retry(a, sink, None, self.target_language);
                    }
                });
            }
            "cancelled" => {
                ui.row().items_center().gap(8).children(|ui| {
                    ui.text("查询已停止").muted();
                    if ui.button("重新查询").small().outline().clicked() {
                        self.lookup(a, sink, &d.query.clone());
                    }
                });
            }
            _ => {}
        }
        if let Some(msg) = d.error.as_ref().or(d.suggestion_error.as_ref()) {
            let t = ui.theme();
            let danger = t.danger;
            ui.row()
                .w_fill()
                .pr(8)
                .gap(8)
                .items_center()
                .rounded_md()
                .overflow_hidden()
                .bg_surface()
                .border(1., t.border)
                .children(|ui| {
                    ui.column().w(3).h_fill().bg(danger).children(|_| {});
                    ui.row()
                        .w_fill()
                        .py(8)
                        .gap(6)
                        .items_center()
                        .children(|ui| {
                            ui.icon(IconName::Warning).size(14).text_color(danger);
                            ui.text(msg).text_sm().w_fill();
                            if ui.button("重试").small().ghost().clicked() {
                                self.lookup(a, sink, &d.query.clone());
                            }
                        });
                });
        }
        if let Some(entry) = &d.entry {
            if let Some(width) = left {
                ui.row().w_fill().items_start().gap(16).children(|ui| {
                    ui.column()
                        .w(width)
                        .gap(10)
                        .children(|ui| self.dictionary_word(ui, a, sink, entry));
                    self.dictionary_examples(ui, entry);
                });
            } else {
                self.dictionary_word(ui, a, sink, entry);
                self.dictionary_examples(ui, entry);
            }
        }
        if left.is_none() {
            self.dictionary_actions(ui, a, sink, d.query_generation);
        }
    }
    fn dictionary_word(
        &mut self,
        ui: &mut Ui<'_>,
        a: &ActionService,
        sink: &CpuiActionSink,
        entry: &DictionaryEntry,
    ) {
        let p = theme::palette(ui);
        let t = ui.theme().clone();
        let accent_color = t.accent;
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text(&entry.word).text_size(25).font_bold();
            ui.spacer();
            ui.row().items_center().gap(6).children(|ui| {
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
                    let (_, response) = ui
                        .row()
                        .h(t.control_height_sm)
                        .px(10)
                        .gap(5)
                        .items_center()
                        .rounded_full()
                        .bg_surface()
                        .border(1., t.border_strong)
                        .hover(|s| s.bg(p.hover_bg).border(1., accent_color))
                        .children_with_response(|ui| {
                            ui.text(format!("{label} /{phone}/")).text_sm();
                            ui.icon(IconName::Volume).size(t.font_size_sm + 2.0);
                        });
                    if response.clicked()
                    {
                        let session_id = self.session_id.clone();
                        let tx = sink.clone();
                        let service = a.clone();
                        let url = uuid::Uuid::new_v4().to_string();
                        self.audio_key = url.clone();
                        self.audio_status = None;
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
        });
        if let Some(msg) = &self.audio_status {
            ui.text(msg).muted().text_sm();
        }
        if !entry.tags.is_empty() {
            ui.text(entry.tags.join(" · ")).muted().text_sm();
        }
        for def in &entry.definitions {
            let (pos, meaning) = split_definition(def);
            let senses = split_senses(meaning);
            let render_senses = |ui: &mut Ui<'_>| {
                if senses.len() > 1 {
                    for (i, sense) in senses.iter().enumerate() {
                        ui.row().w_fill().items_start().gap(6).children(|ui| {
                            ui.text(format!("{}.", i + 1))
                                .muted()
                                .text_sm()
                                .tabular_nums(true);
                            ui.text(*sense).w_fill().selectable();
                        });
                    }
                } else {
                    ui.text(senses.first().copied().unwrap_or(meaning))
                        .w_fill()
                        .selectable();
                }
            };
            if let Some(pos) = pos {
                let muted = t.muted_foreground;
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.row().w_fill().items_start().gap(4).children(|ui| {
                        ui.text("•").w(14).text_color(muted);
                        ui.text(pos).font_semibold();
                    });
                    ui.column().w_fill().pl(18).gap(4).children(render_senses);
                });
            } else if senses.len() > 1 {
                ui.column().w_fill().gap(4).children(render_senses);
            } else {
                let muted = t.muted_foreground;
                ui.row().w_fill().items_start().gap(4).children(|ui| {
                    ui.text("•").w(14).text_color(muted);
                    ui.text(meaning).w_fill().selectable();
                });
            }
        }
        if !entry.forms.is_empty() {
            ui.flow().w_fill().gap(6).children(|ui| {
                for f in &entry.forms {
                    ui.row()
                        .bg(p.header_bg)
                        .rounded_md()
                        .px(10)
                        .py(4)
                        .children(|ui| {
                            ui.text(if f.value.trim().is_empty() {
                                &f.name
                            } else {
                                &f.value
                            })
                            .selectable();
                        });
                }
            });
        }
    }
    fn dictionary_examples(&mut self, ui: &mut Ui<'_>, entry: &DictionaryEntry) {
        let p = theme::palette(ui);
        ui.column()
            .w_fill()
            .rounded(12)
            .bg(p.header_bg)
            .p(16)
            .gap(12)
            .children(|ui| {
                ui.text("双语例句").font_bold();
                if entry.examples.is_empty() {
                    ui.text("暂无例句").muted();
                }
                for (i, ex) in entry.examples.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.row().w_fill().items_start().gap(6).children(|ui| {
                        ui.text(format!("{}.", i + 1)).muted().tabular_nums(true);
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.text(&ex.text).w_fill().selectable();
                            ui.text(&ex.translation).muted().w_fill().selectable();
                        });
                        let copied = self
                            .copied_example
                            .is_some_and(|(idx, until)| idx == i && until > Instant::now());
                        let (icon, label, color) = if copied {
                            (IconName::Check, "已复制", ui.theme().success)
                        } else {
                            (IconName::Copy, "复制例句", ui.theme().muted_foreground)
                        };
                        if reply_icon(ui, icon, label, color, false) {
                            match platform::copy_to_clipboard(
                                Some(ui),
                                &format!("{}\n{}", ex.text, ex.translation),
                            ) {
                                Ok(()) => {
                                    let delay = Duration::from_millis(1400);
                                    self.copied_example = Some((i, Instant::now() + delay));
                                    ui.request_repaint();
                                    ui.request_repaint_after(delay);
                                }
                                Err(err) => self.notice = Some(err),
                            }
                        }
                    });
                }
            });
    }
}
fn split_senses(meaning: &str) -> Vec<&str> {
    let mut depth = 0usize;
    meaning
        .split(|ch| {
            match ch {
                '(' | '（' | '[' | '【' => depth += 1,
                ')' | '）' | ']' | '】' => depth = depth.saturating_sub(1),
                '；' | ';' => return depth == 0,
                _ => {}
            }
            false
        })
        .map(str::trim)
        .filter(|sense| !sense.is_empty())
        .collect()
}

fn split_definition(def: &str) -> (Option<&str>, &str) {
    let def = def.trim();
    let end = if def.starts_with('【') {
        def.find('】').map(|i| i + '】'.len_utf8())
    } else {
        def.find('.')
            .filter(|&i| i > 0 && def[..i].bytes().all(|b| b.is_ascii_alphabetic()))
            .map(|i| i + 1)
    };
    match end {
        Some(i) => (Some(&def[..i]), def[i..].trim_start()),
        None => (None, def),
    }
}
fn dictionary_button(ui: &mut Ui<'_>, icon: cpui_icon::VectorIcon, label: &str) -> bool {
    let p = theme::palette(ui);
    ui.row()
        .rounded_md()
        .bg(p.header_bg)
        .h(28)
        .px(7)
        .gap(4)
        .items_center()
        .hover(|s| s.bg(p.accent_soft))
        .children_with_response(|ui| {
            ui.lucide(icon).size(14);
            ui.text(label).text_sm();
        })
        .1
        .clicked()
}
fn icon(ui: &mut Ui<'_>, name: IconName, label: &str) -> bool {
    ui.button(label)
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
    let shadow = ui.theme().shadow;
    ui.column().w_fill().h_fill().p(10).children(|ui| {
        ui.column()
            .w_fill()
            .h_fill()
            .bg_surface()
            .bordered()
            .rounded(16)
            .overflow_hidden()
            .shadow(8, 1, shadow)
            .gap(0)
            .children(|ui| result_card(ui, s, a, sink, settings))
    })
}
fn reply_icon(
    ui: &mut Ui<'_>,
    icon: IconName,
    label: &str,
    color: cpui::Color,
    disabled: bool,
) -> bool {
    let mut t = ui.theme();
    t.foreground = color;
    t.disabled_opacity = 0.4;
    ui.with_theme(t, |ui| {
        ui.button(label)
            .icon(icon)
            .icon_only()
            .small()
            .ghost()
            .disabled(disabled)
            .tooltip(label)
            .clicked()
            && !disabled
    })
}

fn render_thinking(
    ui: &mut Ui<'_>,
    text: &str,
    open: &mut bool,
    thinking_active: bool,
    duration: Option<Duration>,
    defer_expand: bool,
) -> bool {
    if text.is_empty() {
        return false;
    }
    let t = ui.theme().clone();
    let status = if thinking_active {
        ui.request_repaint_after(Duration::from_millis(100));
        "正在深度思考"
    } else {
        "已深度思考"
    };
    let label = match duration {
        Some(d) => format!("{status} · {:.1}s", d.as_secs_f32()),
        None => status.to_owned(),
    };
    let mut just_expanded = false;
    ui.column().w_fill().gap(6).children(|ui| {
        let p = theme::palette(ui);
        let (_, trigger) = ui
            .row()
            .items_center()
            .gap(6)
            .px(6)
            .py(4)
            .rounded_sm()
            .hover(|s| s.bg(p.hover_bg))
            .children_with_response(|ui| {
                if thinking_active {
                    ui.spinner().size(15);
                } else {
                    ui.lucide(Lucide::Sparkles)
                        .size(15)
                        .color(t.muted_foreground);
                }
                ui.text(&label)
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .tabular_nums(true);
                ui.icon(if *open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .size(14)
                .text_color(t.muted_foreground);
            });
        if trigger.clicked() {
            *open = !*open;
            just_expanded = *open;
            // This frame already has stick_to_end enabled. Grow the row on the next frame.
            if just_expanded && defer_expand {
                ui.request_repaint();
                return;
            }
        }
        if *open {
            ui.row()
                .w_fill()
                .items_stretch()
                .pl(7)
                .gap(10)
                .children(|ui| {
                    ui.column()
                        .w(2)
                        .rounded_full()
                        .bg(t.border_strong)
                        .children(|_| {});
                    ui.column()
                        .w_fill()
                        .text_color(t.muted_foreground)
                        .text_sm()
                        .gap(4)
                        .children(|ui| markdown::render_markdown(ui, text));
                });
        }
    });
    just_expanded
}
fn render_reply(
    ui: &mut Ui<'_>,
    s: &mut ResultSessionState,
    target: usize,
    running: bool,
    streaming_at_end: bool,
    action: &mut ReplyAction,
) {
    use IconName::*;
    let editing = s.editing_reply == Some(target);
    let t = ui.theme().clone();
    ui.key(("reply", target), |ui| {
        ui.column().w_fill().px(2).py(2).gap(6).children(|ui| {
            if running && s.active_reply_slot == Some(target) {
                if let Some(x) = &s.snapshot {
                    let thinking_active = x.content.is_empty();
                    let duration = if thinking_active {
                        s.thinking_started_at.map(|t| t.elapsed())
                    } else {
                        s.thinking_elapsed
                    };
                    if render_thinking(
                        ui,
                        &x.thinking_content,
                        &mut s.streaming_thinking_open,
                        thinking_active,
                        duration,
                        streaming_at_end,
                    ) {
                        s.suppress_auto_scroll = true;
                    }
                    if x.content.is_empty() && x.thinking_content.is_empty() {
                        ui.row().items_center().gap(6).py(2).children(|ui| {
                            ui.spinner().size(15);
                            ui.text("正在生成回答…").text_sm().muted();
                        });
                    } else if !x.content.is_empty() {
                        markdown::render_markdown(ui, &x.content);
                    }
                }
                return;
            }
            let TranscriptItem::Assistant { versions, active } = &mut s.transcript[target] else {
                return;
            };
            let count = versions.len();
            let active = *active;
            let Some(version) = versions.get_mut(active) else {
                return;
            };
            if render_thinking(
                ui,
                &version.thinking_content,
                &mut version.thinking_open,
                false,
                version.thinking_duration,
                streaming_at_end,
            ) {
                s.suppress_auto_scroll = true;
            }
            if editing {
                if ui.input().preedit.is_empty()
                    && ui.shortcut_pressed(Shortcut::command(cpui::Key::Enter))
                {
                    *action = ReplyAction::SaveEdit(target);
                }
                let metrics = ui.font_system().metrics(cpui::Font::ui(t.font_size));
                let line = (metrics.ascent + metrics.descent).ceil();
                let advance = (t.font_size * 1.5).max(line).round();
                let previous = ui.local("edit-response", || None::<cpui::Response>);
                let last_width = ui.local("edit-width", || 0.0_f32);
                let old_draft = s.editing_draft.clone();
                let measured = if s.editing_draft.is_empty() {
                    advance
                } else {
                    previous
                        .and_then(|resp| ui.scroll_metrics(&resp))
                        .map(|m| m.extent)
                        .filter(|&e| e > 0.0)
                        .unwrap_or_else(|| s.editing_draft.lines().count().max(1) as f32 * advance)
                };
                let input_h = measured.max(advance);
                let (response, frame) = ui
                    .column()
                    .w_fill()
                    .bg_surface()
                    .rounded_md()
                    .border(1., t.border)
                    .hover(|s| s.border(1., t.border_strong))
                    .focus_within(|s| s.border(1., t.accent))
                    .p(10)
                    .children_with_response(|ui| {
                        theme::blinking_caret(ui, ("edit-reply", &s.session_id, target), |ui| {
                            ui.textarea(&mut s.editing_draft)
                                .unframed()
                                .w_fill()
                                .h(input_h)
                                .autofocus()
                                .response()
                        })
                    });
                theme::focus_input(ui, &frame, &response);
                ui.local_mut("edit-response", || None, |last| *last = Some(response));
                if previous.is_none()
                    || s.editing_draft != old_draft
                    || (frame.rect().w - last_width).abs() > 0.5
                {
                    ui.local_mut("edit-width", || 0.0_f32, |w| *w = frame.rect().w);
                    ui.request_repaint();
                }
                ui.row().w_fill().justify_end().gap(4).children(|ui| {
                    if ui.button("取消").outline().small().clicked() {
                        *action = ReplyAction::CancelEdit;
                    }
                    if ui.button("保存修改").primary().small().clicked() {
                        *action = ReplyAction::SaveEdit(target);
                    }
                });
                return;
            }
            let content = &version.content;
            markdown::render_markdown(ui, content);
            if let Some(n) = &version.generation_notice {
                ui.column()
                    .w_fill()
                    .bg_muted()
                    .rounded_md()
                    .px(10)
                    .py(6)
                    .children(|ui| {
                        ui.text(n).w_fill().muted();
                    });
            }
            ui.row()
                .w_fill()
                .justify_start()
                .items_center()
                .gap(4)
                .children(|ui| {
                    if reply_icon(ui, Edit, "编辑回复", t.muted_foreground, running) {
                        *action = ReplyAction::StartEdit(target);
                    }
                    if reply_icon(ui, Refresh, "重新生成", t.muted_foreground, running) {
                        *action = ReplyAction::Retry(target);
                    }
                    let copied = s
                        .copied_feedback
                        .is_some_and(|(id, until)| id == target && until > Instant::now());
                    let (icon, label, color) = if copied {
                        (Check, "已复制", t.success)
                    } else {
                        (Copy, "复制回复", t.muted_foreground)
                    };
                    if reply_icon(ui, icon, label, color, false) {
                        *action = ReplyAction::Copy(target, content.to_owned());
                    }
                    if count > 1 {
                        if reply_icon(
                            ui,
                            ChevronLeft,
                            "上一版本",
                            t.muted_foreground,
                            running || active == 0,
                        ) {
                            *action = ReplyAction::SwitchVersion(target, -1);
                        }
                        ui.text(format!("{} / {}", active + 1, count))
                            .text_sm()
                            .muted()
                            .tabular_nums(true);
                        if reply_icon(
                            ui,
                            ChevronRight,
                            "下一版本",
                            t.muted_foreground,
                            running || active + 1 >= count,
                        ) {
                            *action = ReplyAction::SwitchVersion(target, 1);
                        }
                    }
                });
        });
    });
}

fn eudic_book_select(
    ui: &mut Ui<'_>,
    session_id: &str,
    selected: &mut String,
    options: &[(String, &String)],
) {
    let t = ui.theme();
    let current_label = options
        .iter()
        .find(|(k, _)| k == selected)
        .map(|(_, label)| label.as_str())
        .unwrap_or("选择生词本");
    let state_key = ("eudic-book-select", session_id);
    let state = ui.local(state_key, || (false, false));
    let border_color = match state {
        (true, _) => t.accent,
        (false, true) => t.border_strong,
        _ => t.border,
    };
    let (_, trigger) = ui
        .row()
        .w(124.0)
        .h(28)
        .px(8)
        .gap(5)
        .items_center()
        .bg_surface()
        .rounded_md()
        .border(1., border_color)
        .children_with_response(|ui| {
            ui.lucide(Lucide::BookOpen).size(14);
            ui.text(current_label).text_sm().w_fill().truncate();
            ui.icon(IconName::ChevronDown)
                .size(13)
                .text_color(t.muted_foreground);
        });
    let is_open = ui
        .popover(&trigger)
        .children(|ui| {
            result_select_list(ui, selected, options, 120.0, f32::INFINITY);
        })
        .is_some();
    let next = (is_open, trigger.hovered());
    if next != state {
        ui.local_mut(state_key, || (false, false), |v| *v = next);
        ui.request_repaint();
    }
}

fn result_model_select(
    ui: &mut Ui<'_>,
    session_id: &str,
    route: &mut (String, String),
    options: &[((String, String), String)],
    trigger_w: f32,
    window_w: f32,
) -> bool {
    let t = ui.theme();
    let current_label = options
        .iter()
        .find(|(k, _)| k == route)
        .map(|(_, label)| label.as_str())
        .unwrap_or("选择模型");
    let state_key = ("result-model-select", session_id);
    let state = ui.local(state_key, || (false, false));
    let border_color = match state {
        (true, _) => t.accent,
        (false, true) => t.border_strong,
        _ => t.border,
    };
    let (_, trigger) = ui
        .row()
        .w(trigger_w)
        .h(26)
        .px(10)
        .gap(6)
        .items_center()
        .bg_surface()
        .rounded(t.radius_sm)
        .border(1., border_color)
        .children_with_response(|ui| {
            ui.text(current_label).text_sm().w_fill().truncate();
            ui.icon(IconName::ChevronDown)
                .size(13)
                .text_color(t.muted_foreground);
        });
    let mut changed = false;
    let is_open = ui
        .popover(&trigger)
        .children(|ui| {
            let min_w = (trigger_w - t.spacing * 4.0 - 2.0).max(120.0);
            let max_w = (window_w - 36.0).max(min_w);
            changed = result_select_list(ui, route, options, min_w, max_w);
        })
        .is_some();
    let next = (is_open, trigger.hovered());
    if next != state {
        ui.local_mut(state_key, || (false, false), |v| *v = next);
        ui.request_repaint();
    }
    changed
}

fn result_select_list<K: Clone + PartialEq, L: AsRef<str>>(
    ui: &mut Ui<'_>,
    route: &mut K,
    options: &[(K, L)],
    min_w: f32,
    max_w: f32,
) -> bool {
    let t = ui.theme();
    let p = theme::palette(ui);
    let mut changed = false;
    let max_text_w = options
        .iter()
        .map(|(_, label)| {
            ui.font_system()
                .measure(cpui::Font::ui(t.font_size), label.as_ref())
        })
        .fold(0.0, f32::max);

    // Padding, gap, checkmark and extra space for medium weight.
    let list_w = (max_text_w + 52.0).clamp(min_w, max_w);
    let active_bg = p.accent_soft;
    ui.scroll().w(list_w).max_h(260).children(|ui| {
        ui.column().w_fill().gap(2).children(|ui| {
            for (key, label) in options {
                let selected = *route == *key;
                let row = ui
                    .row()
                    .w_fill()
                    .px(10)
                    .py(6)
                    .gap(12)
                    .rounded(7)
                    .items_center();
                let row = if selected {
                    row.bg(active_bg)
                } else {
                    row.hover(|s| s.bg(p.hover_bg))
                };
                let (_, response) = row.children_with_response(|ui| {
                    if selected {
                        ui.text(label.as_ref())
                            .font_medium()
                            .text_color(t.accent)
                            .w_fill()
                            .truncate();
                        ui.icon(IconName::Check).size(14).text_color(t.accent);
                    } else {
                        ui.text(label.as_ref()).w_fill().truncate();
                        ui.row().w(14).h(14).children(|_| {});
                    }
                });
                if response.clicked() {
                    if !selected {
                        *route = key.clone();
                        changed = true;
                    }
                    ui.close_popover();
                }
            }
        });
    });
    changed
}

pub const DICT_TWO_COL_MIN_WIDTH: f32 = 700.0;
pub const DICT_OUTER_CHROME: f32 = 28.0;
const DICT_LEFT_RATIO: f32 = 0.40;
const DICT_COL_CHROME: f32 = 48.0;

pub fn dictionary_window_width(
    fonts: &cpui::FontSystem,
    theme: &cpui::Theme,
    entry: Option<&DictionaryEntry>,
) -> f32 {
    (dictionary_min_two_col_width(fonts, theme, entry) + DICT_OUTER_CHROME).ceil()
}

pub fn dictionary_min_two_col_width(
    fonts: &cpui::FontSystem,
    theme: &cpui::Theme,
    entry: Option<&DictionaryEntry>,
) -> f32 {
    entry.map_or(DICT_TWO_COL_MIN_WIDTH, |entry| {
        (dictionary_word_row_min_width(fonts, theme, entry) / DICT_LEFT_RATIO + DICT_COL_CHROME)
            .max(DICT_TWO_COL_MIN_WIDTH)
    })
}

fn dictionary_word_row_min_width(
    fonts: &cpui::FontSystem,
    t: &cpui::Theme,
    entry: &DictionaryEntry,
) -> f32 {
    let font_size = t.font_size_sm;
    let px = 10.0;
    let icon_gap = 5.0;
    let icon_size = font_size + 2.0;
    let word_w = fonts.measure(cpui::Font::ui(25.0).bold(), &entry.word);
    let mut phonetics_w = 0.0;
    for (label, phone) in [("英", &entry.uk_phone), ("美", &entry.us_phone)] {
        let Some(phone) = phone
            .as_deref()
            .map(|p| p.trim().trim_matches('/').trim())
            .filter(|p| !p.is_empty())
        else {
            continue;
        };
        if phonetics_w > 0.0 {
            phonetics_w += 6.0;
        }
        phonetics_w += fonts.measure(cpui::Font::ui(font_size), &format!("{label} /{phone}/"))
            + px * 2.0
            + icon_gap
            + icon_size
            + 2.0;
    }
    if phonetics_w > 0.0 {
        // The spacer has an 8 px gap on each side.
        phonetics_w += 16.0;
    }
    (word_w + phonetics_w + 4.0).ceil()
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
    let mut action = ReplyAction::None;
    let p = theme::palette(ui);
    let accent = ui.theme().accent;
    let danger = ui.theme().danger;
    let popover_open = ui
        .local(("result-model-select", s.session_id.as_str()), || {
            (false, false)
        })
        .0
        || ui
            .local(("eudic-book-select", s.session_id.as_str()), || {
                (false, false)
            })
            .0;
    if !popover_open && ui.input().preedit.is_empty() && ui.take_key(cpui::Key::Escape) {
        if s.pending_lang_switch.take().is_some() {
        } else if s.editing_reply.is_some() {
            s.clear_edit();
        } else if s.suggestion_pressed || !s.suggestions.is_empty() {
            s.suggestion_pressed = false;
            s.suggestions.clear();
            ui.clear_focus();
        } else if s.notice.take().is_some() {
        } else {
            ui.request_close();
            return false;
        }
    }
    let width = ui.available_width();
    let mut search_anchor: Option<cpui::Rect> = None;
    let compact_header = width < 550.
        && s.dictionary
            .as_ref()
            .is_some_and(|d| d.mode == "dictionary");
    ui.row()
        .w_fill()
        .bg(p.header_bg)
        .px(12)
        .py(7)
        .gap(if compact_header { 2 } else { 6 })
        .drag_window()
        .children(|ui| {
            let action_icon = settings
                .actions
                .iter()
                .find(|item| item.id == s.action_id)
                .map(|item| item.icon.as_str())
                .unwrap_or(if translate { "languages" } else { "sparkles" });
            ui.icon(super::icons::action(action_icon))
                .size(16)
                .text_color(accent);
            ui.text(&s.action_name)
                .font_weight(cpui::FontWeight::BOLD)
                .tooltip(&s.source_text);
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
            let is_dictionary = s
                .dictionary
                .as_ref()
                .is_some_and(|d| d.mode == "dictionary");
            let has_original = !is_dictionary && !s.source_text.trim().is_empty();
            let search_width = (width * 0.34).clamp(170., 260.);
            if !is_dictionary {
                let reserved = if translate { 282.0 } else { 218.0 }
                    + if has_original { 64.0 } else { 0.0 };
                let trigger_w = (width - reserved).clamp(84.0, 180.0);
                let route_changed =
                    result_model_select(ui, &s.session_id, &mut route, &options, trigger_w, width);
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
                if lang_changed && s.transcript.len() > 2 {
                    s.pending_lang_switch = Some(lang);
                    if route_changed {
                        s.retry(a, sink, Some(route), s.target_language);
                    }
                } else if route_changed || lang_changed {
                    let target = if lang_changed {
                        Some(lang)
                    } else {
                        s.target_language
                    };
                    s.retry(a, sink, route_changed.then_some(route), target);
                }
            }
            ui.spacer();
            if is_dictionary {
                search_anchor = s.dictionary_search(ui, a, sink, search_width);
            }
            if has_original {
                let muted = ui.theme().muted_foreground;
                let button = ui.row().h(26).px(8).center().rounded_sm();
                let button = if s.show_original {
                    button
                        .bg(p.accent_soft)
                        .border(1., p.accent_border)
                        .text_color(accent)
                } else {
                    button
                        .border(1., accent.alpha(0.))
                        .text_color(if s.original_button_hovered {
                            accent
                        } else {
                            muted
                        })
                        .hover(|st| st.bg(p.accent_soft))
                };
                let (_, response) = button.children_with_response(|ui| {
                    ui.text(if s.show_original {
                        "隐藏原文"
                    } else {
                        "显示原文"
                    })
                    .text_sm();
                });
                if s.original_button_hovered != response.hovered() {
                    s.original_button_hovered = response.hovered();
                    ui.request_repaint();
                }
                if response.clicked() {
                    s.show_original = !s.show_original;
                }
            }
            if ui
                .row()
                .rounded_sm()
                .when(s.pinned, |r| {
                    r.bg(p.accent_soft)
                        .border(1., p.accent_border)
                        .text_color(accent)
                })
                .children(|ui| {
                    let label = if s.pinned { "取消置顶" } else { "置顶窗口" };
                    let pin = ui.button(label).icon(Pin).icon_only().small();
                    if s.pinned {
                        pin.link().tooltip(label).clicked()
                    } else {
                        pin.ghost().tooltip(label).clicked()
                    }
                })
            {
                s.pinned = !s.pinned;
                ui.set_always_on_top(s.pinned);
            }
            open = icon(ui, Settings, "设置");
            if icon(ui, Close, "关闭") {
                ui.request_close();
            }
        });
    ui.separator();
    let is_dictionary = s
        .dictionary
        .as_ref()
        .is_some_and(|d| d.mode == "dictionary");
    let entry = s
        .dictionary
        .as_ref()
        .filter(|_| is_dictionary)
        .and_then(|d| d.entry.as_ref());
    let min_two_col_width = dictionary_min_two_col_width(ui.font_system(), &ui.theme(), entry);
    if let Some(d) = s.dictionary.as_ref().filter(|_| entry.is_some()) {
        if s.auto_sized_generation.is_none() {
            s.auto_sized_generation = Some(d.query_generation);
            let (win_w, win_h) = ui.window_size();
            let target_w = (min_two_col_width + DICT_OUTER_CHROME).ceil();
            if (win_w - target_w).abs() > 1.0 && win_h > 0.0 {
                ui.set_window_size(target_w, win_h);
                s.last_known_size = (target_w, win_h);
            }
        }
    }
    let left = (is_dictionary && width >= min_two_col_width)
        .then_some((width - DICT_COL_CHROME) * DICT_LEFT_RATIO);
    let streaming_at_end = running
        && !is_dictionary
        && !s.suppress_auto_scroll
        && s.active_reply_slot
            .is_none_or(|slot| slot + 1 >= s.transcript.len());
    ui.scroll()
        .bg(p.canvas_bg)
        .w_fill()
        .h_fill()
        .when(streaming_at_end, |area| area.stick_to_end())
        .children(|ui| {
            ui.column().w_fill().px(16).py(14).gap(12).children(|ui| {
                if let Some(next_lang) = s.pending_lang_switch {
                    let t = ui.theme();
                    let warning = t.warning;
                    let mut confirm = false;
                    let mut cancel = false;
                    ui.row()
                        .w_fill()
                        .pr(8)
                        .gap(8)
                        .items_center()
                        .rounded_md()
                        .overflow_hidden()
                        .bg_surface()
                        .border(1., t.border)
                        .children(|ui| {
                            ui.column().w(3).h_fill().bg(warning).children(|_| {});
                            ui.row()
                                .w_fill()
                                .py(8)
                                .gap(6)
                                .items_center()
                                .children(|ui| {
                                    ui.icon(Warning).size(14).text_color(warning);
                                    ui.text("切换目标语言将清空当前多轮对话历史")
                                        .text_sm()
                                        .w_fill();
                                    cancel = ui.button("取消").small().ghost().clicked();
                                    confirm = ui.button("确认切换").small().outline().clicked();
                                });
                        });
                    if cancel {
                        s.pending_lang_switch = None;
                    } else if confirm {
                        s.pending_lang_switch = None;
                        s.retry(a, sink, None, Some(next_lang));
                    }
                }
                if let Some(d) = s
                    .dictionary
                    .as_ref()
                    .filter(|d| d.mode == "dictionary")
                    .cloned()
                {
                    s.dictionary_panel(ui, a, sink, &d, left);
                } else {
                    if s.show_original && !s.source_text.trim().is_empty() {
                        ui.scroll()
                            .w_fill()
                            .max_h(150)
                            .bg(p.header_bg)
                            .rounded_md()
                            .px(10)
                            .py(8)
                            .children(|ui| {
                                ui.text(&s.source_text)
                                    .w_fill()
                                    .muted()
                                    .text_sm()
                                    .selectable();
                            });
                    }
                    for i in 0..s.transcript.len() {
                        match &s.transcript[i] {
                            TranscriptItem::User {
                                content,
                                attachments,
                            } => {
                                ui.column()
                                    .w_fill()
                                    .rounded(12)
                                    .px(12)
                                    .py(8)
                                    .gap(4)
                                    .bg(p.user_bubble_bg)
                                    .border(1., p.user_bubble_border)
                                    .children(|ui| {
                                        if !content.is_empty() {
                                            ui.text(content).w_fill().selectable();
                                        }
                                        if !attachments.is_empty() {
                                            ui.flow().w_fill().gap(4).children(|ui| {
                                                for file in attachments {
                                                    ui.badge(preview(&file.name, 22))
                                                        .tooltip(&file.name);
                                                }
                                            });
                                        }
                                    });
                            }
                            TranscriptItem::Assistant { .. } => {
                                render_reply(ui, s, i, running, streaming_at_end, &mut action)
                            }
                        }
                    }
                }
                if let Some(err) = &s.error {
                    let t = ui.theme();
                    ui.row()
                        .w_fill()
                        .pr(8)
                        .gap(8)
                        .items_stretch()
                        .rounded_md()
                        .overflow_hidden()
                        .bg_surface()
                        .border(1., t.border)
                        .children(|ui| {
                            ui.column().w(3).h_fill().bg(danger).children(|_| {});
                            ui.column().w_fill().py(8).gap(6).children(|ui| {
                                ui.row().w_fill().gap(6).items_center().children(|ui| {
                                    ui.icon(Warning).size(14).text_color(danger);
                                    ui.text(err).w_fill().selectable();
                                });
                                ui.row().gap(6).children(|ui| {
                                    retry |= ui.button("重试").small().disabled(running).clicked();
                                    open |= ui.button("打开设置").small().outline().clicked();
                                });
                            });
                        });
                }
                if let Some(msg) = s.notice.clone() {
                    let t = ui.theme();
                    let warning = t.warning;
                    let mut dismiss = false;
                    ui.row()
                        .w_fill()
                        .pr(6)
                        .gap(8)
                        .items_center()
                        .rounded_md()
                        .overflow_hidden()
                        .bg_surface()
                        .border(1., t.border)
                        .children(|ui| {
                            ui.column().w(3).h_fill().bg(warning).children(|_| {});
                            ui.row()
                                .w_fill()
                                .py(6)
                                .gap(6)
                                .items_center()
                                .children(|ui| {
                                    ui.icon(Warning).size(14).text_color(warning);
                                    ui.text(&msg).text_sm().w_fill().selectable();
                                    dismiss = icon(ui, Close, "关闭提示");
                                });
                        });
                    if dismiss {
                        s.notice = None;
                    }
                }
            });
        });
    match action {
        ReplyAction::None => {}
        ReplyAction::StartEdit(target) => {
            s.editing_draft = s.active_reply_content(target).to_owned();
            s.editing_reply = Some(target);
        }
        ReplyAction::SaveEdit(slot) | ReplyAction::SwitchVersion(slot, _) => {
            let idx = s.assistant_index_of(slot);
            if let TranscriptItem::Assistant { versions, active } = &mut s.transcript[slot] {
                let (next, content) = match action {
                    ReplyAction::SwitchVersion(_, delta) => {
                        let next = active.saturating_add_signed(delta).min(versions.len() - 1);
                        (next, versions[next].content.clone())
                    }
                    _ => (*active, s.editing_draft.clone()),
                };
                if a.update_assistant_message(&s.session_id, idx, content) {
                    *active = next;
                    if matches!(action, ReplyAction::SaveEdit(_)) {
                        versions[next].content = std::mem::take(&mut s.editing_draft);
                    }
                    if s.editing_reply == Some(slot) {
                        s.clear_edit();
                    }
                    s.copied_feedback = None;
                } else {
                    s.notice = Some("无法同步回复，请重试。".into());
                }
            }
        }
        ReplyAction::CancelEdit => s.clear_edit(),
        ReplyAction::Retry(slot) => s.retry_slot(a, sink, slot),
        ReplyAction::Copy(target, text) => match platform::copy_to_clipboard(Some(ui), &text) {
            Ok(()) => {
                let delay = Duration::from_millis(1400);
                s.copied_feedback = Some((target, Instant::now() + delay));
                ui.request_repaint();
                ui.request_repaint_after(delay);
            }
            Err(e) => s.notice = Some(e),
        },
    }
    if retry {
        if let Some(d) = s.dictionary.as_ref().filter(|d| d.mode == "dictionary") {
            s.lookup(a, sink, &d.query.clone())
        } else {
            s.retry(a, sink, None, s.target_language)
        }
    }
    ui.column()
        .bg(p.canvas_bg)
        .w_fill()
        .px(12)
        .pt(4)
        .pb(12)
        .gap(6)
        .children(|ui| {
            if let (Some(width), Some(d)) = (left, s.dictionary.as_ref()) {
                let generation = d.query_generation;
                ui.row()
                    .w_fill()
                    .px(4)
                    .gap(16)
                    .items_start()
                    .children(|ui| {
                        ui.column()
                            .w(width)
                            .gap(5)
                            .children(|ui| s.dictionary_actions(ui, a, sink, generation));
                        ui.column()
                            .w_fill()
                            .gap(6)
                            .children(|ui| composer(ui, s, a, sink, running));
                    });
            } else {
                composer(ui, s, a, sink, running);
            }
        });
    let mut any_pressed = false;
    let mut selected = None;
    if let (Some(anchor), Some(d)) = (
        search_anchor,
        s.dictionary.as_ref().filter(|d| d.mode == "dictionary"),
    ) {
        let items = if s.dictionary_query_input == d.query {
            &d.suggestions
        } else if s.suggesting_query {
            &s.suggestions
        } else {
            &d.suggestions
        };
        if !items.is_empty() {
            let t = ui.theme();
            ui.overlay(cpui::Place::Below(anchor))
                .w(anchor.w)
                .bg_surface()
                .border(1., t.border)
                .rounded(10)
                .shadow_md()
                .p(4)
                .gap(2)
                .children(|ui| {
                    for x in items.iter().take(6) {
                        let (_, response) = ui
                            .row()
                            .w_fill()
                            .px(8)
                            .py(6)
                            .gap(8)
                            .items_center()
                            .rounded(6)
                            .hover(|st| st.bg(p.hover_bg))
                            .children_with_response(|ui| {
                                ui.text(&x.word).text_sm().font_medium();
                                if !x.explanation.trim().is_empty() {
                                    ui.text(&x.explanation)
                                        .text_sm()
                                        .muted()
                                        .w_fill()
                                        .truncate();
                                }
                            });
                        any_pressed |= response.pressed();
                        if response.clicked() {
                            selected = Some(x.word.clone());
                        }
                    }
                });
        }
    }
    s.suggestion_pressed = selected.is_none() && any_pressed;
    if let Some(word) = selected {
        ui.clear_focus();
        s.lookup(a, sink, &word);
    }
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
    let mut paths = Vec::new();
    if let Some(outcome) = ui.file_dialog_outcome(&picker) {
        if let cpui::FileDialogOutcome::Chosen(chosen) = outcome {
            paths.extend_from_slice(chosen);
        }
        if s.file_dialog_open {
            s.file_dialog_open = false;
            if s.pinned {
                ui.set_always_on_top(true);
            }
            ui.focus_window();
        }
    }
    paths.extend_from_slice(ui.dropped_files());
    if !paths.is_empty() {
        match read_attachments_from_paths(&s.follow_up_attachments, &paths) {
            Ok(files) => {
                s.follow_up_attachments = files;
                s.invalidate()
            }
            Err(e) => s.notice = Some(e),
        }
    }
    let mut send = false;
    let mut stop = false;
    if !s.suggesting_query && !s.suggestions.is_empty() {
        ui.flow().w_fill().gap(3).children(|ui| {
            for x in s.suggestions.iter().take(6) {
                if ui.button(&x.word).small().outline().clicked() {
                    s.follow_up = x.word.clone();
                    send = true;
                }
            }
        });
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
                        ui.text(format_size(file.size)).muted().tabular_nums(true);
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
        let t = ui.theme().clone();
        // Consume Enter before the multiline editor handles it, only for this editor.
        let previous = ui.local("composer-response", || None::<cpui::Response>);
        if previous.is_some_and(|response| response.focused())
            && !ui.input().shift
            && ui.input().preedit.is_empty()
        {
            let command = ui.shortcut_pressed(Shortcut::command(cpui::Key::Enter));
            if command
                || previous.is_some_and(|response| ui.key_pressed_on(&response, cpui::Key::Enter))
            {
                ui.take_key(cpui::Key::Enter);
                send = true;
            }
        }
        let metrics = ui.font_system().metrics(cpui::Font::ui(t.font_size));
        let line = (metrics.ascent + metrics.descent).ceil();
        let advance = (t.font_size * 1.5).max(line).round();
        let max_height = advance * 4.0;
        // Match the scroll extent, which includes a full advance for the last line.
        let measured = if s.follow_up.is_empty() {
            advance
        } else {
            previous
                .and_then(|resp| ui.scroll_metrics(&resp))
                .map(|m| m.extent)
                .filter(|&e| e > 0.0)
                .unwrap_or(advance)
        };
        let input_h = measured.clamp(advance, max_height);
        let pad_top = ((32.0 - line) / 2.0).max(2.0).round();
        let pad_bottom = (32.0 - pad_top - advance).max(2.0).round();
        let last_width = ui.local("composer-width", || 0.0_f32);
        let ((response, can_send), frame) = ui
            .row()
            .w_fill()
            .min_h(42)
            .pl(6)
            .pr(6)
            .py(5)
            .gap(6)
            .items_stretch()
            .bg_surface()
            .rounded(21)
            .border(1., t.border)
            .hover(|s| s.border(1., t.border_strong))
            .focus_within(|s| s.border(1., t.accent))
            .children_with_response(|ui| {
                ui.column().justify_start().children(|ui| {
                    let mut attach_t = ui.theme();
                    attach_t.radius = 16.;
                    attach_t.control_height = 32.;
                    attach_t.foreground = t.muted_foreground;
                    let clicked = ui.with_theme(attach_t, |ui| {
                        ui.button("添加附件")
                            .icon(Paperclip)
                            .icon_only()
                            .ghost()
                            .w(32)
                            .tooltip("添加附件")
                            .clicked()
                    });
                    if clicked && !s.file_dialog_open {
                        s.file_dialog_open = true;
                        s.was_focused = false;
                        s.pointer_seen = false;
                        s.pointer_left_at = None;
                        if s.pinned {
                            ui.set_always_on_top(false);
                        }
                        ui.show_file_dialog(&picker, FileDialog::open_files().title("选择附件"));
                    }
                });
                let response = ui
                    .column()
                    .w_fill()
                    .min_h(32)
                    .pt(pad_top)
                    .pb(pad_bottom)
                    .children(|ui| {
                        theme::blinking_caret(ui, ("result-follow-up", &s.session_id), |ui| {
                            ui.textarea(&mut s.follow_up)
                                .unframed()
                                .w_fill()
                                .h(input_h)
                                .placeholder("继续追问或输入新指令…")
                                .response()
                        })
                    });
                let can_send = !running
                    && s.editing_reply.is_none()
                    && (!s.follow_up.trim().is_empty() || !s.follow_up_attachments.is_empty());
                ui.column().justify_end().children(|ui| {
                    let enabled = running || can_send;
                    let mut btn_t = ui.theme();
                    btn_t.radius = 16.;
                    btn_t.control_height = 32.;
                    btn_t.foreground = if enabled {
                        t.accent_foreground
                    } else {
                        t.muted_foreground
                    };
                    let clicked = ui.with_theme(btn_t, |ui| {
                        let bg = if enabled { t.accent } else { t.muted };
                        let hover = if enabled { t.accent_hover } else { t.muted };
                        let row = ui
                            .row()
                            .size(32, 32)
                            .center()
                            .rounded_full()
                            .bg(bg)
                            .when(enabled, |r| r.hover(|s| s.bg(hover)));
                        row.children(|ui| {
                            if running {
                                ui.button("停止生成")
                                    .icon(Stop)
                                    .icon_only()
                                    .ghost()
                                    .w(32)
                                    .tooltip("停止生成")
                                    .clicked()
                            } else {
                                ui.button("发送")
                                    .icon(Send)
                                    .icon_only()
                                    .ghost()
                                    .w(32)
                                    .disabled(!can_send)
                                    .tooltip("发送")
                                    .clicked()
                            }
                        })
                    });
                    if clicked {
                        if running {
                            stop = true;
                        } else if can_send {
                            send = true;
                        }
                    }
                });
                (response, can_send)
            });
        if s.follow_up != old || (frame.rect().w - last_width).abs() > 0.5 {
            ui.local_mut("composer-width", || 0.0_f32, |w| *w = frame.rect().w);
            ui.request_repaint();
        }
        theme::focus_input(ui, &frame, &response);
        ui.local_mut("composer-response", || None, |last| *last = Some(response));
        if stop {
            match a.cancel(sink, &s.session_id) {
                Ok(_) => s.sync(a),
                Err(e) => s.error = Some(e.to_string()),
            }
        } else if send && can_send {
            s.submit(a, sink)
        } else if translate && s.follow_up != old && s.follow_up_attachments.is_empty() {
            s.suggest(a, sink, false)
        }
    });
}
