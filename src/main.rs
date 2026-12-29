mod audio;
mod icons;
mod models;
mod notes;
mod stt;
mod theme;

use audio::AudioCapture;
use chrono::Local;
use iced::futures::SinkExt;
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path};
use iced::widget::{
    button, column, container, pick_list, progress_bar, row, rule, scrollable, space, svg, text,
    text_editor, text_input, Column, Row,
};
use iced::{
    Alignment, Color, Element, Font, Length, Point, Rectangle, Size, Subscription, Task, Theme,
};
use models::{default_language, LanguageOption, ModelLoadEvent, LANGUAGES};
use notes::{Note, NotesStore};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use stt::{append_segment, SttEvent, SttWorkerHandle};
use theme::Palette;
use tokio::sync::mpsc as tokio_mpsc;

const WAVEFORM_BARS: usize = 20;

fn main() -> iced::Result {
    iced::application(TinyNotesApp::boot, TinyNotesApp::update, TinyNotesApp::view)
        .title(TinyNotesApp::title)
        .theme(TinyNotesApp::theme)
        .subscription(TinyNotesApp::subscription)
        .window_size(Size::new(1080.0, 720.0))
        .antialiasing(true)
        .default_font(Font::with_name("Fira Sans"))
        .run()
}

#[derive(Debug, Clone)]
enum ModelStatus {
    Idle,
    Downloading {
        label: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Loading {
        pack: String,
    },
    Ready {
        pack: String,
    },
    Error,
}

enum RecordingState {
    Idle,
    Recording {
        note_id: String,
        base_text: String,
        committed_text: String,
        partial_open: String,
        partial_tail: String,
        started_at: Instant,
        device_name: String,
        audio: AudioCapture,
        worker: SttWorkerHandle,
    },
    Finishing {
        note_id: String,
        base_text: String,
        committed_text: String,
        _worker: SttWorkerHandle,
    },
}

struct TinyNotesApp {
    store: NotesStore,
    notes: Vec<Note>,
    selected_id: String,
    editor_content: text_editor::Content,
    search_query: String,
    dark_mode: bool,

    selected_language: LanguageOption,
    loaded_packs: HashMap<String, Arc<tinyasr::Models>>,
    model_status: ModelStatus,
    pending_auto_record: bool,

    recording: RecordingState,
    audio_levels: VecDeque<f32>,
    last_error: Option<String>,
    copied_until: Option<Instant>,
    now: Instant,
}

#[derive(Debug, Clone)]
enum Message {
    SelectNote(String),
    NewNote,
    DeleteSelectedNote,
    TitleChanged(String),
    EditorAction(text_editor::Action),
    SearchChanged(String),
    ToggleTheme,
    CopyNote,
    LanguageSelected(LanguageOption),
    RetryModelLoad,
    ModelEvent(ModelLoadEvent),
    ToggleRecording,
    SttEvent(SttEvent),
    Tick(Instant),
    DismissError,
}

impl TinyNotesApp {
    fn boot() -> (Self, Task<Message>) {
        let store = NotesStore::default_store();
        let notes = store.load();
        let selected_id = notes[0].id.clone();
        let editor_content = text_editor::Content::with_text(&notes[0].body);
        let selected_language = default_language();

        let mut levels = VecDeque::with_capacity(WAVEFORM_BARS);
        for _ in 0..WAVEFORM_BARS {
            levels.push_back(0.06);
        }

        let app = Self {
            store,
            notes,
            selected_id,
            editor_content,
            search_query: String::new(),
            dark_mode: false,
            selected_language,
            loaded_packs: HashMap::new(),
            model_status: ModelStatus::Idle,
            pending_auto_record: false,
            recording: RecordingState::Idle,
            audio_levels: levels,
            last_error: None,
            copied_until: None,
            now: Instant::now(),
        };

        let load_task = spawn_model_load(selected_language.pack);
        (app, load_task)
    }

    fn title(&self) -> String {
        if let Some(note) = self.current_note() {
            let t = note.display_title();
            if self.is_recording() {
                format!("● {t} — TinyNotes")
            } else {
                format!("{t} — TinyNotes")
            }
        } else {
            "TinyNotes".to_string()
        }
    }

    fn theme(&self) -> Theme {
        if self.dark_mode {
            Theme::Dark
        } else {
            Theme::Light
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let timer = if self.is_recording() || self.copied_until.is_some() {
            iced::time::every(Duration::from_millis(120)).map(Message::Tick)
        } else {
            Subscription::none()
        };

        let keys = iced::keyboard::listen().filter_map(|event| {
            use iced::keyboard::{key::Named, Event, Key};
            match event {
                Event::KeyPressed { key, modifiers, .. } if modifiers.command() => match key {
                    Key::Character(c) if c.eq_ignore_ascii_case("n") => Some(Message::NewNote),
                    Key::Character(c) if c.eq_ignore_ascii_case("m") => {
                        Some(Message::ToggleRecording)
                    }
                    Key::Named(Named::Space) => Some(Message::ToggleRecording),
                    _ => None,
                },
                _ => None,
            }
        });

        Subscription::batch([timer, keys])
    }

    fn is_recording(&self) -> bool {
        matches!(self.recording, RecordingState::Recording { .. })
    }

    fn is_finishing(&self) -> bool {
        matches!(self.recording, RecordingState::Finishing { .. })
    }

    fn current_note(&self) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == self.selected_id)
    }

    fn current_note_mut(&mut self) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.id == self.selected_id)
    }

    fn persist_notes(&self) {
        self.store.save(&self.notes);
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SelectNote(id) => {
                if id == self.selected_id {
                    return Task::none();
                }
                // Stop active recording cleanly before switching notes
                if self.is_recording() {
                    self.stop_recording();
                }
                if let Some(note) = self.notes.iter().find(|n| n.id == id) {
                    self.selected_id = id;
                    self.editor_content = text_editor::Content::with_text(&note.body);
                }
                Task::none()
            }

            Message::NewNote => {
                if self.is_recording() {
                    self.stop_recording();
                }
                let note = Note::new("", "");
                let id = note.id.clone();
                self.notes.insert(0, note);
                self.selected_id = id;
                self.editor_content = text_editor::Content::new();
                self.search_query.clear();
                self.persist_notes();
                Task::none()
            }

            Message::DeleteSelectedNote => {
                if self.is_recording() {
                    self.stop_recording();
                }
                if let Some(pos) = self.notes.iter().position(|n| n.id == self.selected_id) {
                    self.notes.remove(pos);
                }
                if self.notes.is_empty() {
                    let fresh = Note::new("", "");
                    self.selected_id = fresh.id.clone();
                    self.notes.push(fresh);
                    self.editor_content = text_editor::Content::new();
                } else {
                    self.selected_id = self.notes[0].id.clone();
                    self.editor_content = text_editor::Content::with_text(&self.notes[0].body);
                }
                self.persist_notes();
                Task::none()
            }

            Message::TitleChanged(new_title) => {
                if let Some(note) = self.current_note_mut() {
                    note.title = new_title;
                    note.updated_at = Local::now();
                }
                self.persist_notes();
                Task::none()
            }

            Message::EditorAction(action) => {
                let is_edit = action.is_edit();
                self.editor_content.perform(action);
                if is_edit {
                    let new_body = self.editor_content.text();
                    if let Some(note) = self.current_note_mut() {
                        note.body = new_body.clone();
                        note.updated_at = Local::now();
                    }
                    // If user edits while recording, keep their latest text as the new base
                    if let RecordingState::Recording {
                        base_text,
                        committed_text,
                        ..
                    } = &mut self.recording
                    {
                        *base_text = new_body;
                        committed_text.clear();
                    }
                    self.persist_notes();
                }
                Task::none()
            }

            Message::SearchChanged(q) => {
                self.search_query = q;
                Task::none()
            }

            Message::ToggleTheme => {
                self.dark_mode = !self.dark_mode;
                Task::none()
            }

            Message::CopyNote => {
                if let Some(note) = self.current_note() {
                    let full = if note.title.trim().is_empty() {
                        note.body.clone()
                    } else if note.body.trim().is_empty() {
                        note.title.clone()
                    } else {
                        format!("{}\n\n{}", note.title.trim(), note.body)
                    };
                    self.copied_until = Some(Instant::now() + Duration::from_secs(2));
                    return iced::clipboard::write(full);
                }
                Task::none()
            }

            Message::LanguageSelected(lang) => {
                if lang == self.selected_language {
                    return Task::none();
                }
                if self.is_recording() {
                    self.stop_recording();
                }
                self.selected_language = lang;
                self.last_error = None;

                if self.loaded_packs.contains_key(lang.pack) {
                    self.model_status = ModelStatus::Ready {
                        pack: lang.pack.to_string(),
                    };
                    return Task::none();
                }

                spawn_model_load(lang.pack)
            }

            Message::RetryModelLoad => {
                self.last_error = None;
                spawn_model_load(self.selected_language.pack)
            }

            Message::ModelEvent(ev) => match ev {
                ModelLoadEvent::Progress {
                    label,
                    downloaded,
                    total,
                } => {
                    self.model_status = ModelStatus::Downloading {
                        label,
                        downloaded,
                        total,
                    };
                    Task::none()
                }
                ModelLoadEvent::Loading { pack } => {
                    self.model_status = ModelStatus::Loading { pack };
                    Task::none()
                }
                ModelLoadEvent::Ready { pack, models } => {
                    self.loaded_packs.insert(pack.clone(), models);
                    if self.selected_language.pack == pack {
                        self.model_status = ModelStatus::Ready { pack };
                        if self.pending_auto_record {
                            self.pending_auto_record = false;
                            return self.start_recording();
                        }
                    }
                    Task::none()
                }
                ModelLoadEvent::Error(err) => {
                    self.pending_auto_record = false;
                    self.model_status = ModelStatus::Error;
                    self.last_error = Some(err);
                    Task::none()
                }
            },

            Message::ToggleRecording => {
                if self.is_recording() {
                    self.stop_recording();
                    return Task::none();
                }
                if self.is_finishing() {
                    return Task::none();
                }

                self.last_error = None;

                // If model isn't ready yet, queue recording automatically as soon as it finishes loading
                if !self.loaded_packs.contains_key(self.selected_language.pack) {
                    self.pending_auto_record = true;
                    if matches!(self.model_status, ModelStatus::Idle | ModelStatus::Error) {
                        return spawn_model_load(self.selected_language.pack);
                    }
                    return Task::none();
                }

                self.start_recording()
            }

            Message::SttEvent(ev) => {
                match ev {
                    SttEvent::Level(level) => {
                        if self.is_recording() {
                            if self.audio_levels.len() >= WAVEFORM_BARS {
                                self.audio_levels.pop_front();
                            }
                            self.audio_levels.push_back(level.max(0.06));
                        }
                    }
                    SttEvent::Partial { open, tail } => {
                        if let RecordingState::Recording {
                            partial_open,
                            partial_tail,
                            ..
                        } = &mut self.recording
                        {
                            *partial_open = open;
                            *partial_tail = tail;
                        }
                    }
                    SttEvent::Commit(segment) => {
                        let updated = match &mut self.recording {
                            RecordingState::Recording {
                                note_id,
                                base_text,
                                committed_text,
                                partial_open,
                                partial_tail,
                                ..
                            } => {
                                append_segment(committed_text, &segment);
                                partial_open.clear();
                                partial_tail.clear();
                                Some((note_id.clone(), compose_note_body(base_text, committed_text)))
                            }
                            RecordingState::Finishing {
                                note_id,
                                base_text,
                                committed_text,
                                ..
                            } => {
                                append_segment(committed_text, &segment);
                                Some((note_id.clone(), compose_note_body(base_text, committed_text)))
                            }
                            RecordingState::Idle => None,
                        };
                        if let Some((note_id, full_body)) = updated {
                            self.apply_transcribed_body(&note_id, full_body);
                        }
                    }
                    SttEvent::Replace(formatted_all) => {
                        let updated = match &mut self.recording {
                            RecordingState::Recording {
                                note_id,
                                base_text,
                                committed_text,
                                ..
                            }
                            | RecordingState::Finishing {
                                note_id,
                                base_text,
                                committed_text,
                                ..
                            } => {
                                *committed_text = formatted_all;
                                Some((note_id.clone(), compose_note_body(base_text, committed_text)))
                            }
                            RecordingState::Idle => None,
                        };
                        if let Some((note_id, full_body)) = updated {
                            self.apply_transcribed_body(&note_id, full_body);
                        }
                    }
                    SttEvent::Error(err) => {
                        self.last_error = Some(err);
                    }
                    SttEvent::Finished => {
                        self.recording = RecordingState::Idle;
                        for lvl in &mut self.audio_levels {
                            *lvl = 0.06;
                        }
                    }
                }
                Task::none()
            }

            Message::Tick(now) => {
                self.now = now;
                if let Some(until) = self.copied_until {
                    if now >= until {
                        self.copied_until = None;
                    }
                }
                Task::none()
            }

            Message::DismissError => {
                self.last_error = None;
                Task::none()
            }
        }
    }

    fn start_recording(&mut self) -> Task<Message> {
        let Some(models) = self.loaded_packs.get(self.selected_language.pack).cloned() else {
            return Task::none();
        };

        let (event_tx, mut event_rx) = tokio_mpsc::unbounded_channel::<SttEvent>();
        let (mut worker, audio_tx) = match SttWorkerHandle::start(
            models,
            self.selected_language.code.to_string(),
            event_tx.clone(),
        ) {
            Ok(pair) => pair,
            Err(e) => {
                self.last_error = Some(e);
                return Task::none();
            }
        };

        let audio = match AudioCapture::start(audio_tx, event_tx) {
            Ok(cap) => cap,
            Err(e) => {
                worker.stop();
                self.last_error = Some(e);
                return Task::none();
            }
        };

        let device_name = audio.device_name.clone();
        let base_text = self.editor_content.text();
        let note_id = self.selected_id.clone();

        for lvl in &mut self.audio_levels {
            *lvl = 0.08;
        }
        self.now = Instant::now();

        self.recording = RecordingState::Recording {
            note_id,
            base_text,
            committed_text: String::new(),
            partial_open: String::new(),
            partial_tail: String::new(),
            started_at: Instant::now(),
            device_name,
            audio,
            worker,
        };

        Task::stream(iced::stream::channel(64, async move |mut output| {
            while let Some(ev) = event_rx.recv().await {
                if output.send(Message::SttEvent(ev)).await.is_err() {
                    break;
                }
            }
        }))
    }

    fn stop_recording(&mut self) {
        let prev = std::mem::replace(&mut self.recording, RecordingState::Idle);
        if let RecordingState::Recording {
            note_id,
            base_text,
            committed_text,
            mut audio,
            mut worker,
            ..
        } = prev
        {
            audio.stop();
            worker.stop();
            self.recording = RecordingState::Finishing {
                note_id,
                base_text,
                committed_text,
                _worker: worker,
            };
        }
    }

    fn apply_transcribed_body(&mut self, note_id: &str, full_body: String) {
        if let Some(note) = self.notes.iter_mut().find(|n| n.id == note_id) {
            note.body = full_body.clone();
            note.updated_at = Local::now();
        }
        if self.selected_id == note_id {
            self.editor_content = text_editor::Content::with_text(&full_body);
        }
        self.persist_notes();
    }

    fn view(&self) -> Element<'_, Message> {
        let p = Palette::for_mode(self.dark_mode);

        let sidebar = self.view_sidebar(p);
        let editor = self.view_editor_pane(p);

        row![
            sidebar,
            rule::vertical(1).style(theme::divider_style(p)),
            editor,
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_sidebar(&self, p: Palette) -> Element<'_, Message> {
        let header = row![
            row![
                svg(icons::note_icon())
                    .width(18)
                    .height(18)
                    .style(theme::svg_tint(p.accent)),
                text("TinyNotes")
                    .size(17)
                    .color(p.text_primary)
                    .font(Font {
                        weight: iced::font::Weight::Bold,
                        ..Font::with_name("Fira Sans")
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            space::horizontal(),
            button(
                svg(if self.dark_mode {
                    icons::sun_icon()
                } else {
                    icons::moon_icon()
                })
                .width(16)
                .height(16)
                .style(theme::svg_tint(p.text_secondary))
            )
            .padding(7)
            .style(theme::icon_button_style(p, false))
            .on_press(Message::ToggleTheme),
            button(
                row![
                    svg(icons::plus_icon())
                        .width(15)
                        .height(15)
                        .style(theme::svg_tint(p.accent)),
                    text("New").size(13).color(p.accent),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
            )
            .padding([6, 10])
            .style(theme::primary_accent_button(p))
            .on_press(Message::NewNote),
        ]
        .align_y(Alignment::Center)
        .spacing(6);

        let search = text_input("Search notes...", &self.search_query)
            .on_input(Message::SearchChanged)
            .padding([8, 12])
            .size(13)
            .style(theme::search_input_style(p));

        let q = self.search_query.trim().to_lowercase();
        let filtered: Vec<&Note> = self
            .notes
            .iter()
            .filter(|n| {
                q.is_empty()
                    || n.title.to_lowercase().contains(&q)
                    || n.body.to_lowercase().contains(&q)
            })
            .collect();

        let count_label = text(if filtered.len() == 1 {
            "1 Note".to_string()
        } else {
            format!("{} Notes", filtered.len())
        })
        .size(11)
        .color(p.text_muted);

        let mut list_col = Column::new().spacing(4);
        if filtered.is_empty() {
            list_col = list_col.push(
                container(text("No matching notes").size(13).color(p.text_muted))
                    .padding(16)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            );
        } else {
            for note in filtered {
                let selected = note.id == self.selected_id;
                let title_str = truncate_chars(note.display_title(), 28);
                let time_str = note.formatted_time();
                let preview_str = note.preview();

                let card_content = column![
                    row![
                        text(title_str)
                            .size(14)
                            .color(p.text_primary)
                            .font(Font {
                                weight: iced::font::Weight::Semibold,
                                ..Font::with_name("Fira Sans")
                            }),
                        space::horizontal(),
                        text(time_str).size(11).color(p.text_muted),
                    ]
                    .align_y(Alignment::Center),
                    text(preview_str).size(12).color(p.text_secondary),
                ]
                .spacing(4);

                let card_btn = button(card_content)
                    .width(Length::Fill)
                    .padding([10, 12])
                    .style(theme::note_card_button(p, selected))
                    .on_press(Message::SelectNote(note.id.clone()));

                list_col = list_col.push(card_btn);
            }
        }

        let notes_scroll = scrollable(list_col)
            .height(Length::Fill)
            .style(theme::subtle_scrollable_style(p));

        let model_footer = self.view_model_status_badge(p);

        container(
            column![
                header,
                search,
                row![count_label].padding([0, 4]),
                notes_scroll,
                model_footer,
            ]
            .spacing(12)
            .height(Length::Fill),
        )
        .width(275)
        .height(Length::Fill)
        .padding(14)
        .style(theme::sidebar_style(p))
        .into()
    }

    fn view_model_status_badge(&self, p: Palette) -> Element<'_, Message> {
        let content: Element<'_, Message> = match &self.model_status {
            ModelStatus::Idle => row![text("Initializing TinyASR...").size(11).color(p.text_muted)]
                .into(),
            ModelStatus::Downloading {
                label,
                downloaded,
                total,
            } => {
                let pct = total
                    .filter(|&t| t > 0)
                    .map(|t| (*downloaded as f32 / t as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                let size_text = if let Some(t) = total {
                    format!(
                        "{:.1} / {:.1} MB",
                        *downloaded as f64 / 1_048_576.0,
                        *t as f64 / 1_048_576.0
                    )
                } else {
                    format!("{:.1} MB", *downloaded as f64 / 1_048_576.0)
                };
                column![
                    row![
                        text(label).size(11).color(p.text_primary),
                        space::horizontal(),
                        text(size_text).size(11).color(p.text_muted),
                    ],
                    progress_bar(0.0..=1.0, pct)
                        .girth(5)
                        .style(theme::progress_style(p)),
                ]
                .spacing(6)
                .into()
            }
            ModelStatus::Loading { pack } => {
                text(format!("Loading TinyASR ({pack})...")).size(11).color(p.accent).into()
            }
            ModelStatus::Ready { pack } => row![
                container(space::horizontal().width(7).height(7)).style(move |_| {
                    container::Style {
                        background: Some(iced::Background::Color(p.success)),
                        border: iced::Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
                text(format!("TinyASR ready · {pack}"))
                    .size(11)
                    .color(p.text_secondary),
            ]
            .spacing(7)
            .align_y(Alignment::Center)
            .into(),
            ModelStatus::Error => row![
                text("Model offline").size(11).color(p.danger),
                space::horizontal(),
                button(text("Retry").size(11).color(p.accent))
                    .padding([2, 8])
                    .style(theme::primary_accent_button(p))
                    .on_press(Message::RetryModelLoad),
            ]
            .align_y(Alignment::Center)
            .into(),
        };

        container(content)
            .width(Length::Fill)
            .padding([9, 11])
            .style(theme::model_badge_style(p))
            .into()
    }

    fn view_editor_pane(&self, p: Palette) -> Element<'_, Message> {
        let Some(note) = self.current_note() else {
            return container(text("Select or create a note").color(p.text_muted))
                .width(Length::Fill)
                .height(Length::Fill)
                .center(Length::Fill)
                .style(theme::editor_bg_style(p))
                .into();
        };

        let copied = self
            .copied_until
            .map(|until| self.now < until)
            .unwrap_or(false);

        let meta_text = format!(
            "{}  ·  {} words",
            note.formatted_full_time(),
            note.word_count()
        );

        let lang_picker = pick_list(
            LANGUAGES,
            Some(self.selected_language),
            Message::LanguageSelected,
        )
        .text_size(12)
        .padding([6, 10])
        .style(theme::language_picker_style(p));

        let copy_btn = button(
            row![
                svg(if copied {
                    icons::check_icon()
                } else {
                    icons::copy_icon()
                })
                .width(15)
                .height(15)
                .style(theme::svg_tint(if copied {
                    p.success
                } else {
                    p.text_secondary
                })),
                text(if copied { "Copied" } else { "Copy" })
                    .size(12)
                    .color(if copied { p.success } else { p.text_secondary }),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding([6, 10])
        .style(theme::icon_button_style(p, false))
        .on_press(Message::CopyNote);

        let delete_btn = button(
            svg(icons::trash_icon())
                .width(15)
                .height(15)
                .style(theme::svg_tint(p.text_secondary)),
        )
        .padding(7)
        .style(theme::icon_button_style(p, true))
        .on_press(Message::DeleteSelectedNote);

        let toolbar = row![
            text(meta_text).size(12).color(p.text_muted),
            space::horizontal(),
            text("Language:").size(12).color(p.text_muted),
            lang_picker,
            copy_btn,
            delete_btn,
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let title_field = text_input("Untitled Note", &note.title)
            .on_input(Message::TitleChanged)
            .size(28)
            .font(Font {
                weight: iced::font::Weight::Bold,
                ..Font::with_name("Fira Sans")
            })
            .padding([6, 0])
            .style(theme::title_input_style(p));

        let body_editor = text_editor(&self.editor_content)
            .placeholder("Start typing, or click the mic button below to dictate...")
            .on_action(Message::EditorAction)
            .size(16)
            .padding(0)
            .height(Length::Fill)
            .style(theme::body_editor_style(p));

        let mut center_col = Column::new()
            .spacing(10)
            .width(Length::Fill)
            .height(Length::Fill);

        if let Some(err) = &self.last_error {
            let banner = container(
                row![
                    text(err).size(12).color(p.danger),
                    space::horizontal(),
                    button(text("Dismiss").size(11).color(p.danger))
                        .padding([2, 8])
                        .style(theme::icon_button_style(p, true))
                        .on_press(Message::DismissError),
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(theme::error_banner_style(p));
            center_col = center_col.push(banner);
        }

        center_col = center_col
            .push(toolbar)
            .push(rule::horizontal(1).style(theme::divider_style(p)))
            .push(title_field)
            .push(body_editor);

        // Live streaming preview pill while speaking
        if let RecordingState::Recording {
            partial_open,
            partial_tail,
            ..
        } = &self.recording
        {
            if !partial_open.is_empty() || !partial_tail.is_empty() {
                let mut preview_row = Row::new().spacing(5).align_y(Alignment::Center);
                preview_row = preview_row.push(
                    text("LIVE")
                        .size(10)
                        .color(p.mic_rec_bg)
                        .font(Font {
                            weight: iced::font::Weight::Bold,
                            ..Font::with_name("Fira Sans")
                        }),
                );
                if !partial_open.is_empty() {
                    preview_row = preview_row.push(text(partial_open).size(14).color(p.text_primary));
                }
                if !partial_tail.is_empty() {
                    preview_row = preview_row.push(text(partial_tail).size(14).color(p.text_muted));
                }

                let live_box = container(preview_row)
                    .width(Length::Fill)
                    .padding([10, 14])
                    .style(theme::live_preview_style(p));
                center_col = center_col.push(live_box);
            }
        }

        let dock = self.view_mic_dock(p, note.char_count());
        center_col = center_col.push(
            container(dock)
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .padding([4, 0]),
        );

        container(center_col)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([16, 36])
            .style(theme::editor_bg_style(p))
            .into()
    }

    fn view_mic_dock(&self, p: Palette, char_count: usize) -> Element<'_, Message> {
        let is_rec = self.is_recording();
        let is_finishing = self.is_finishing();
        let model_busy = matches!(
            self.model_status,
            ModelStatus::Downloading { .. } | ModelStatus::Loading { .. }
        );

        let (btn_icon, btn_label, enabled) = if is_rec {
            (icons::stop_icon(), "Stop", true)
        } else if is_finishing {
            (icons::mic_icon(), "Finalizing...", false)
        } else if self.pending_auto_record && model_busy {
            (icons::mic_icon(), "Starting soon...", false)
        } else {
            (icons::mic_icon(), "Dictate", true)
        };

        let icon_fg = if !enabled {
            p.text_muted
        } else if is_rec {
            p.mic_rec_fg
        } else {
            p.mic_idle_fg
        };

        let mut mic_btn = button(
            row![
                svg(btn_icon)
                    .width(17)
                    .height(17)
                    .style(theme::svg_tint(icon_fg)),
                text(btn_label)
                    .size(14)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::with_name("Fira Sans")
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([10, 20])
        .style(theme::mic_button_style(p, is_rec));

        if enabled {
            mic_btn = mic_btn.on_press(Message::ToggleRecording);
        }

        let status_side: Element<'_, Message> = match &self.recording {
            RecordingState::Recording {
                started_at,
                device_name,
                ..
            } => {
                let elapsed = self.now.saturating_duration_since(*started_at).as_secs();
                let mins = elapsed / 60;
                let secs = elapsed % 60;
                let waveform = Canvas::new(WaveformMeter {
                    levels: self.audio_levels.iter().copied().collect(),
                    color: p.mic_rec_bg,
                })
                .width(110)
                .height(26);

                row![
                    waveform,
                    column![
                        text(format!("Listening · {mins:02}:{secs:02}"))
                            .size(12)
                            .color(p.mic_rec_bg)
                            .font(Font {
                                weight: iced::font::Weight::Semibold,
                                ..Font::with_name("Fira Sans")
                            }),
                        text(truncate_chars(device_name, 26))
                            .size(10)
                            .color(p.text_muted),
                    ]
                    .spacing(1),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .into()
            }
            RecordingState::Finishing { .. } => text("Polishing final sentence...")
                .size(12)
                .color(p.accent)
                .into(),
            RecordingState::Idle => {
                let hint = match &self.model_status {
                    ModelStatus::Downloading {
                        downloaded, total, ..
                    } => {
                        if let Some(t) = total.filter(|&x| x > 0) {
                            let pct = ((*downloaded as f64 / t as f64) * 100.0).round() as u32;
                            format!("Downloading {} model ({pct}%)...", self.selected_language.label)
                        } else {
                            format!("Downloading {} model...", self.selected_language.label)
                        }
                    }
                    ModelStatus::Loading { .. } => {
                        format!("Loading {} model...", self.selected_language.label)
                    }
                    _ => format!(
                        "{} · {} chars · Ctrl+M to dictate",
                        self.selected_language.label, char_count
                    ),
                };
                text(hint).size(12).color(p.text_secondary).into()
            }
        };

        container(
            row![mic_btn, status_side]
                .spacing(16)
                .align_y(Alignment::Center),
        )
        .padding([8, 18])
        .style(theme::dock_style(p, is_rec))
        .into()
    }
}

fn spawn_model_load(pack: &'static str) -> Task<Message> {
    Task::stream(iced::stream::channel(32, async move |mut output| {
        let (tx, mut rx) = tokio_mpsc::unbounded_channel::<ModelLoadEvent>();
        let handle = tokio::spawn(async move {
            models::ensure_and_load_pack(pack, move |ev| {
                let _ = tx.send(ev);
            })
            .await;
        });

        while let Some(ev) = rx.recv().await {
            if output.send(Message::ModelEvent(ev)).await.is_err() {
                break;
            }
        }
        let _ = handle.await;
    }))
}

fn compose_note_body(base: &str, dictated: &str) -> String {
    if dictated.is_empty() {
        return base.to_string();
    }
    if base.is_empty() {
        return dictated.to_string();
    }
    let mut out = base.to_string();
    append_segment(&mut out, dictated);
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

struct WaveformMeter {
    levels: Vec<f32>,
    color: Color,
}

impl canvas::Program<Message> for WaveformMeter {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let count = self.levels.len().max(1);
        let gap = 2.5;
        let total_gap = gap * (count.saturating_sub(1) as f32);
        let bar_w = ((bounds.width - total_gap) / count as f32).max(2.0);
        let mid_y = bounds.height * 0.5;

        for (i, &lvl) in self.levels.iter().enumerate() {
            let h = (lvl.clamp(0.06, 1.0) * (bounds.height - 2.0)).max(3.0);
            let x = i as f32 * (bar_w + gap);
            let y = mid_y - h * 0.5;
            let bar = Path::rounded_rectangle(Point::new(x, y), Size::new(bar_w, h), (bar_w * 0.5).into());
            let alpha = 0.45 + 0.55 * lvl.clamp(0.0, 1.0);
            frame.fill(
                &bar,
                Color::from_rgba(self.color.r, self.color.g, self.color.b, alpha),
            );
        }

        vec![frame.into_geometry()]
    }
}
