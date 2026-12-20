use crate::{
    app::{self, PopperApp},
    bridge::CpuiActionSink,
    desktop::DesktopIntegration,
    theme,
    ui::{self, result::ResultSessionState, settings::SettingsSection, toolbar::ToolbarState},
};
use popper_core::{
    actions::ActionService,
    dictionary::{DictionaryEntry, DictionarySnapshot, Example, WordForm},
    models::*,
    selection::SelectionEvent,
    settings::SettingsRepository,
};
use std::{
    fs, io,
    path::Path,
    sync::{Arc, mpsc},
};

type Error = Box<dyn std::error::Error>;
pub fn render_all(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = std::env::temp_dir().join(format!("popper-preview-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&temp).map_err(|e| e.to_string())?;
    let result = render(dir, &temp.join("settings.json"));
    let cleanup = fs::remove_dir_all(temp);
    result
        .and(cleanup.map_err(Error::from))
        .map_err(|e| e.to_string())
}

fn provider(id: &str, kind: ProviderKind, url: &str, models: &[&str]) -> ProviderConfig {
    ProviderConfig {
        id: id.into(),
        name: id.into(),
        kind,
        dsh_workspace: None,
        enabled: true,
        base_url: url.into(),
        models: models
            .iter()
            .map(|&m| ProviderModel {
                id: m.into(),
                name: m.into(),
                thinking_levels: vec![],
                thinking_capability: None,
            })
            .collect(),
    }
}

fn render(dir: &Path, path: &Path) -> Result<(), Error> {
    let config = AppSettings {
        providers: vec![
            provider(
                "OpenAI",
                ProviderKind::Openai,
                "https://api.openai.com/v1",
                &["gpt-4o", "gpt-4o-mini", "o3"],
            ),
            provider(
                "DSH",
                ProviderKind::Dsh,
                "http://127.0.0.1:8080",
                &["qwen/qwen3", "deepseek/deepseek-r1"],
            ),
        ],
        default_ai: DefaultAiModel {
            provider_id: "DSH".into(),
            model_id: "qwen/qwen3".into(),
        },
        ..Default::default()
    };
    fs::write(path, serde_json::to_vec(&config)?)?;
    let settings = Arc::new(SettingsRepository::new(path)?);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _guard = rt.enter();
    let (tx, rx) = mpsc::channel();
    let actions = ActionService::new(settings.clone())?;
    let app = PopperApp::build(
        settings,
        actions,
        CpuiActionSink::new(rt.handle().clone(), tx),
        rx,
        DesktopIntegration::new(true).ok_or("desktop unavailable")?,
        vec![],
    )?;
    let mut view = View {
        app,
        draw: ui::settings::show,
    };
    use SettingsSection::*;
    for (name, section) in [
        ("settings-general", General),
        ("settings-actions", Actions),
        ("settings-language", Language),
        ("settings-screen", Screen),
    ] {
        view.app.settings_ui.section = section;
        view.save(dir, name, (1020, 680))?;
        if section == General {
            view.save(dir, "settings-dark", (1020, 680))?;
        }
    }
    view.app.settings_ui.section = Actions;
    let page = view.app.settings_ui.page;
    let filter = std::mem::take(&mut view.app.public_settings.filter);
    view.app.settings_ui.page = ui::settings::ActionPage::Filter;
    view.app.public_settings.filter.mode = FilterMode::Blacklist;
    view.app.public_settings.filter.entries = [
        ("Photoshop.exe", "Adobe Photoshop"),
        ("League of Legends.exe", "英雄联盟"),
        ("WeChat.exe", "微信"),
        ("Code.exe", "Visual Studio Code"),
        ("Steam.exe", "Steam"),
    ]
    .into_iter()
    .map(|(id, name)| FilteredApplication {
        id: id.into(),
        name: name.into(),
        enabled: true,
    })
    .collect();
    view.save(dir, "settings-filter", (1020, 960))?;
    view.app.settings_ui.page = page;
    view.app.public_settings.filter = filter;
    view.app.settings_ui.recording_shortcut = Some(ui::settings::ShortcutTarget::QuickAsk);
    view.save(dir, "settings-shortcut-recording", (1020, 680))?;
    view.app.settings_ui.recording_shortcut = None;
    view.app.settings_ui.action = view
        .app
        .public_settings
        .actions
        .iter()
        .find(|item| item.id == "summary")
        .cloned();
    view.draw = |ui, a| {
        if !ui.is_dialog_open("action-editor") {
            ui.open_dialog("action-editor");
        }
        ui::settings::show(ui, a)
    };
    view.save(dir, "settings-action-editor", (1020, 680))?;
    view.app.settings_ui.close();
    view.app.settings_ui.section = General;
    view.app.settings_ui.provider.models = provider(
        "",
        ProviderKind::Openai,
        "",
        &[
            "deepseek-chat",
            "deepseek-reasoner",
            "deepseek-v3-250324",
            "gpt-4o-mini",
        ],
    )
    .models
    .into_iter()
    .map(|m| (m, true))
    .collect();
    view.app.settings_ui.provider.probe_status = Some((true, "连接成功 · 128 ms".into()));
    view.draw = |ui, a| {
        if !ui.is_dialog_open("add-provider") {
            ui.open_dialog("add-provider");
        }
        ui::settings::show(ui, a)
    };
    view.save(dir, "settings-add-provider", (1020, 680))?;
    view.app.settings_ui.close();
    let SelectionEvent::Selection(payload) = app::demo_selection() else {
        return Err("missing demo selection".into());
    };
    view.app.toolbar = ToolbarState::new(payload);
    view.draw = ui::toolbar::show;
    for (name, expanded) in [("toolbar-pill", false), ("toolbar-ask", true)] {
        view.app.toolbar.ask_expanded = expanded;
        view.save(dir, name, view.app.toolbar.size(&view.app.public_settings))?;
    }
    view.draw = ui::quick_ask::show;
    view.save(dir, "quick-ask", (560, view.app.quick_ask.height()))?;
    view.draw = |ui, app| {
        ui::result::show(
            ui,
            &mut app.result_sessions[0],
            &app.actions,
            &app.sink,
            &app.public_settings,
        );
    };
    for (name, mut state) in [("result-ai", ai()), ("result-dict", dictionary())] {
        let model = &view.app.public_settings.default_ai;
        state.selected_provider_id = Some(model.provider_id.clone());
        state.selected_model_id = Some(model.model_id.clone());
        view.app.result_sessions.push_front(state);
        let size = (520, if name == "result-ai" { 536 } else { 440 });
        view.save(dir, name, size)?;
    }
    Ok(())
}
struct View {
    app: PopperApp,
    draw: fn(&mut cpui::Ui<'_>, &mut PopperApp),
}
impl cpui::App for View {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        (self.draw)(ui, &mut self.app)
    }
}
impl View {
    fn save(&mut self, dir: &Path, name: &str, (w, h): (i32, i32)) -> Result<(), Error> {
        let mut target = cpui::Offscreen::new(w as f32, h as f32, 2.)?;
        let (light, dark) = theme::themes(&self.app.public_settings);
        let mut ctx = cpui::Context::new(if name.ends_with("-dark") { dark } else { light });
        for _ in 0..if matches!(name, "settings-add-provider" | "settings-action-editor") {
            24
        } else {
            2
        } {
            ctx.frame(&mut target, self);
        }
        let shot = target.snapshot();
        write_png(
            &dir.join(format!("{name}.png")),
            shot.width,
            shot.height,
            &shot.pixels,
        )?;
        Ok(())
    }
}
fn ai() -> ResultSessionState {
    use ui::result::{ReplyVersion, TranscriptItem};
    let content = r#"### 总能量
**质能关系** $E = mc^2$，质量之和为 $\sum_{i=1}^n \alpha_i$。
```python
energy = sum(masses) * c**2
```"#;
    ResultSessionState {
        action_id: "explain".into(),
        action_name: "解释".into(),
        source_text: "Mass and energy are equivalent.".into(),
        transcript: vec![
            TranscriptItem::Assistant {
                versions: ["质量和能量等价。", "质量可以换算为静能。"]
                    .map(|text| ReplyVersion {
                        content: text.into(),
                        ..Default::default()
                    })
                    .into(),
                active: 1,
            },
            TranscriptItem::User {
                content: "多个物体的静能如何求和？".into(),
                attachments: vec![],
            },
            TranscriptItem::Assistant {
                versions: vec![ReplyVersion {
                    content: content.into(),
                    thinking_duration: Some(std::time::Duration::from_millis(1800)),
                    thinking_open: true,
                    thinking_content: "分别计算各物体的静能。\n\n将各项相加，得到总静能。".into(),
                    ..Default::default()
                }],
                active: 0,
            },
        ],
        committed_request_id: Some("answer".into()),
        snapshot: Some(ActionSnapshot {
            session_id: "preview".into(),
            session_generation: SessionGeneration(1),
            request_id: "answer".into(),
            request_generation: RequestGeneration(2),
            action_id: "explain".into(),
            status: ActionSnapshotStatus::Completed,
            content: content.into(),
            thinking_content: "分别计算各物体的静能。\n\n将各项相加，得到总静能。".into(),
            last_sequence: EventSequence::FIRST,
            last_content_sequence: EventSequence::FIRST,
            content_scalar_count: content.chars().count() as u64,
            generation_notice: None,
            error_code: None,
            error_message: None,
            retryable: false,
        }),
        ..Default::default()
    }
}

fn dictionary() -> ResultSessionState {
    let word = "serendipity";
    ResultSessionState {
        action_id: "translate".into(),
        action_name: "翻译".into(),
        source_text: word.into(),
        dictionary_query_input: word.into(),
        dictionary: Some(DictionarySnapshot {
            session_id: "preview".into(),
            revision: 1,
            query_generation: 1,
            query: word.into(),
            mode: "dictionary".into(),
            status: "completed".into(),
            suggestions: vec![],
            error: None,
            suggestion_error: None,
            entry: Some(DictionaryEntry {
                word: word.into(),
                uk_phone: Some("ˌserənˈdɪpəti".into()),
                us_phone: Some("ˌserənˈdɪpəti".into()),
                definitions: vec!["n. 意外发现美好事物的能力；机缘巧合".into()],
                tags: vec!["GRE".into(), "名词".into()],
                forms: vec![WordForm {
                    name: "形容词".into(),
                    value: "serendipitous".into(),
                }],
                examples: vec![Example {
                    text: "It was pure serendipity that we met.".into(),
                    translation: "我们的相遇纯属美妙的巧合。".into(),
                }],
            }),
        }),
        ..Default::default()
    }
}
fn write_png(path: &Path, width: u32, height: u32, pixels: &[u32]) -> io::Result<()> {
    use io::Write;
    let mut file = fs::File::create(path)?;
    file.write_all(b"\x89PNG\r\n\x1a\n")?;
    let mut chunk = |kind: &[u8; 4], data: &[u8]| -> io::Result<()> {
        file.write_all(&(data.len() as u32).to_be_bytes())?;
        file.write_all(kind)?;
        file.write_all(data)?;
        let mut crc = !0u32;
        for &byte in kind.iter().chain(data) {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb88320 } else { 0 };
            }
        }
        file.write_all(&(!crc).to_be_bytes())
    };
    let mut header = [0; 13];
    header[..4].copy_from_slice(&width.to_be_bytes());
    header[4..8].copy_from_slice(&height.to_be_bytes());
    header[8..10].copy_from_slice(&[8, 6]);
    chunk(b"IHDR", &header)?;
    // Each preview row fits in a single stored DEFLATE block.
    let mut z = vec![0x78, 0x01];
    let (mut a, mut b) = (1u32, 0u32);
    let len = u16::try_from(1 + 4 * width).map_err(io::Error::other)?;
    for (y, row) in pixels.chunks_exact(width as usize).enumerate() {
        z.push(u8::from(y + 1 == height as usize));
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        let start = z.len();
        z.push(0);
        for p in row {
            z.extend(p.rotate_left(8).to_be_bytes());
        }
        for &v in &z[start..] {
            a = (a + v as u32) % 65521;
            b = (b + a) % 65521;
        }
    }
    z.extend(((b << 16) | a).to_be_bytes());
    chunk(b"IDAT", &z)?;
    chunk(b"IEND", &[])
}
