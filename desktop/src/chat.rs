use crate::style;
use eframe::egui::{
    self, Align, Align2, Frame, Key, Label, Margin, Modal, Modifiers, RichText, ScrollArea,
    TextEdit, Ui, vec2,
};
use open_cfo_core::{
    Store,
    ai::{Mode, Settings},
    chat::{Reply, Request},
};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const WIDTH: f32 = 372.0;
const MULTI_TOOL_PROMPT: &str = "Compare spending and check for duplicates";
const PROMPTS: [&str; 4] = [
    "Spending by category this year",
    "Search statements for ride sharing",
    "What’s my net worth?",
    "Categorize GRAB as Travel",
];

enum Message {
    Question(String),
    Answer(String, Vec<String>, Vec<&'static str>),
    Error(String),
}

enum Update {
    Step(&'static str),
    Finished(Result<Reply, String>),
}

#[derive(Default)]
struct Conversation {
    messages: Vec<Message>,
    draft: String,
    context: Option<String>,
    proposal: Option<String>,
    pending: Option<Receiver<Update>>,
    steps: Vec<&'static str>,
    reveal_latest: bool,
}

#[derive(Default)]
pub struct Chat {
    pub open: bool,
    provider: &'static str,
    model: String,
    share_summaries: bool,
    focus: bool,
    conversation: Conversation,
}

impl Chat {
    pub fn toggle(&mut self, store: &Store) -> open_cfo_core::Result<()> {
        if !self.open {
            self.sync_settings(&store.ai_settings()?, store.openai_mode()?);
            self.focus = true;
        }
        self.open = !self.open;
        Ok(())
    }

    fn sync_settings(&mut self, settings: &Settings, mode: Mode) {
        let (provider, model) = settings.chat_model(mode);
        let share_summaries = settings.shares_summaries(mode);
        if provider != self.provider
            || model != self.model
            || share_summaries != self.share_summaries
        {
            self.clear();
            self.provider = provider;
            self.model = model.to_owned();
            self.share_summaries = share_summaries;
        }
    }

    pub fn clear(&mut self) {
        // Dropping the receiver discards late steps and replies (including proposals)
        // from a previous month, currency or version of the ledger.
        self.conversation = Conversation::default();
    }

    fn request(&mut self, month: &str, currency: &str) -> Request {
        let chat = &mut self.conversation;
        let question = chat.draft.trim().to_owned();
        chat.draft.clear();
        chat.messages.push(Message::Question(question.clone()));
        chat.reveal_latest = true;
        Request {
            question,
            month: month.into(),
            currency: currency.into(),
            // Only a successful answer can re-establish the target of “those”.
            context: chat.context.take(),
            provider: self.provider.into(),
            model: self.model.clone(),
            share_summaries: self.share_summaries,
        }
    }

    fn send(&mut self, request: Request, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("ask-cfo".into())
            .spawn(move || {
                let publish = |update| {
                    if tx.send(update).is_ok() {
                        ctx.request_repaint();
                    }
                };
                let reply = Store::local()
                    .and_then(|store| {
                        store.chat_with_progress(request, |step| publish(Update::Step(step)))
                    })
                    .map_err(|error| error.to_string());
                publish(Update::Finished(reply));
            }) {
            Ok(_) => self.conversation.pending = Some(rx),
            Err(error) => self
                .conversation
                .messages
                .push(Message::Error(error.to_string())),
        }
    }

    fn poll(&mut self) {
        let chat = &mut self.conversation;
        let Some(rx) = &chat.pending else { return };
        // A local answer can arrive in the same frame as all its steps.
        let result = loop {
            match rx.try_recv() {
                Ok(Update::Step(step)) => chat.steps.push(step),
                Ok(Update::Finished(reply)) => break reply,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    break Err("The chat request stopped. Try again.".into());
                }
            }
        };
        let steps = std::mem::take(&mut chat.steps);
        chat.pending = None;
        chat.reveal_latest = true;
        match result {
            Ok(reply) => {
                chat.context = reply.context;
                chat.proposal = reply.proposal;
                chat.messages
                    .push(Message::Answer(reply.text, reply.lines, steps));
            }
            Err(error) => chat.messages.push(Message::Error(error)),
        }
    }

    pub fn applied(&mut self, result: open_cfo_core::Result<String>) {
        let chat = &mut self.conversation;
        chat.context = None;
        chat.messages.push(match result {
            Ok(text) => Message::Answer(text, Vec::new(), Vec::new()),
            Err(error) => Message::Error(error.to_string()),
        });
        chat.reveal_latest = true;
        self.focus = true;
    }

    pub fn overlay(&self, ui: &Ui) -> bool {
        self.open && ui.ctx().content_rect().width() < 920.0 + WIDTH
    }

    // The only path that returns a proposal is a deliberate press of Apply.
    pub fn show(&mut self, ui: &mut Ui, month: &str, currency: &str) -> Option<String> {
        if !self.open {
            return None;
        }
        self.poll();
        let frame = Frame::NONE.fill(style::SIDEBAR).inner_margin(18);
        if self.overlay(ui) {
            let id = egui::Id::unique("ask-cfo-drawer");
            let size = vec2(WIDTH, ui.ctx().content_rect().height());
            let drawer = Modal::new(id)
                .area(
                    Modal::default_area(id)
                        .anchor(Align2::RIGHT_TOP, vec2(0.0, 0.0))
                        .default_size(size),
                )
                .frame(frame)
                .backdrop_color(style::INK.gamma_multiply(0.16))
                .show(ui.ctx(), |ui| {
                    ui.set_width(size.x - frame.total_margin().sum().x);
                    ui.set_height(size.y - frame.total_margin().sum().y);
                    self.contents(ui, month, currency)
                });
            if drawer.should_close() {
                self.open = false;
            }
            drawer.inner
        } else {
            egui::Panel::right("ask-cfo")
                .exact_size(WIDTH)
                .resizable(false)
                .show_separator_line(true)
                .frame(frame)
                .show(ui, |ui| self.contents(ui, month, currency))
                .inner
        }
    }

    fn contents(&mut self, ui: &mut Ui, month: &str, currency: &str) -> Option<String> {
        ui.horizontal(|ui| {
            style::mark(ui, 21.0);
            ui.label(RichText::new("Ask CFO").size(21.0).strong());
            style::right(ui, |ui| {
                if ui.button("×").on_hover_text("Close chat").clicked() {
                    self.open = false;
                }
                if ui.button("Clear").clicked() {
                    self.clear();
                    self.focus = true;
                }
            });
        });
        let scope = if month.is_empty() {
            "No statement month".to_owned()
        } else {
            format!("{}  ·  {currency}", style::month_label(month))
        };
        ui.strong(scope);
        if self.provider == "local" {
            style::caption(
                ui,
                "Built-in  ·  Offline. Your question stays on this device.",
            );
        } else {
            let (provider, notice) = match (self.provider, self.share_summaries) {
                ("openai", false) => (
                    "OpenAI",
                    "Only your question goes to OpenAI. Your ledger and chat history stay on this device.",
                ),
                ("openai", true) => (
                    "OpenAI",
                    "OpenAI can use your question and calculated summaries. Summaries exclude merchant names, transaction rows, PDF text and chat history.",
                ),
                _ => (
                    "Ollama",
                    "Local Ollama can use your question, matching transactions and PDF excerpts. Chat history is not sent.",
                ),
            };
            let model = format!("{provider}  ·  {}", self.model);
            ui.add(Label::new(RichText::new(&model).color(style::ACCENT)).truncate())
                .on_hover_text(model);
            style::caption(ui, notice);
        }
        ui.separator();
        let chat = &mut self.conversation;
        ScrollArea::vertical()
            .id_salt("conversation")
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 52.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 6.0);
                if chat.messages.is_empty() {
                    ui.add_space(8.0);
                    ui.heading("How can I help?");
                    ui.weak("Ask about your money or suggest an edit. You review each change before it’s saved.");
                    ui.add_space(4.0);
                    let example = (self.provider != "local").then_some(MULTI_TOOL_PROMPT);
                    for prompt in example.into_iter().chain(PROMPTS) {
                        let button = egui::Button::new(prompt)
                            .right_text(())
                            .min_size(vec2(ui.available_width(), 34.0));
                        if ui.add(button).clicked() {
                            chat.draft = prompt.into();
                            self.focus = true;
                        }
                    }
                    style::caption(ui, "Start with “Always categorize” to create a rule for future imports.");
                }
                for (index, message) in chat.messages.iter().enumerate() {
                    if chat.reveal_latest && index + 1 == chat.messages.len() {
                        ui.scroll_to_cursor(Some(Align::TOP));
                    }
                    message.show(ui, index);
                }
                if chat.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(chat.steps.last().copied().unwrap_or("Opening ledger…"));
                    });
                }
            });
        chat.reveal_latest = false;
        if chat.proposal.is_some() {
            return ui
                .horizontal(|ui| {
                    ui.strong("Review changes");
                    let mut apply = false;
                    style::right(ui, |ui| {
                        // Keep Apply away from the spot the Send button occupied.
                        if ui.button("Cancel").clicked() {
                            chat.proposal = None;
                            chat.messages.push(Message::Answer(
                                "Canceled. Nothing changed.".into(),
                                Vec::new(),
                                Vec::new(),
                            ));
                            chat.reveal_latest = true;
                            self.focus = true;
                        }
                        apply = ui
                            .add(style::primary("Apply").min_size(vec2(78.0, 36.0)))
                            .clicked();
                    });
                    if apply { chat.proposal.take() } else { None }
                })
                .inner;
        }
        if self.composer(ui) {
            let request = self.request(month, currency);
            self.send(request, ui.ctx().clone());
        }
        None
    }

    fn composer(&mut self, ui: &mut Ui) -> bool {
        let chat = &mut self.conversation;
        ui.horizontal(|ui| {
            let mut edit = TextEdit::singleline(&mut chat.draft)
                .id(egui::Id::unique("ask-cfo-question"))
                .return_key(None)
                .hint_text("Ask a question or suggest an edit…")
                .margin(Margin::symmetric(9, 8))
                .desired_width(ui.available_width() - 98.0)
                .show(ui);
            // Clear must also forget questions in egui's persistent undo buffer.
            if chat.draft.is_empty() {
                edit.state.clear_undoer();
                edit.state.store(ui.ctx(), edit.response.id);
            }
            let enter = edit.response.has_focus()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            let ready = chat.pending.is_none() && !chat.draft.trim().is_empty();
            let send = ui.add_enabled(ready, style::primary("Send").min_size(vec2(68.0, 36.0)));
            let submit = ready && (enter || send.clicked());
            if (self.focus || submit) && ui.is_visible() {
                edit.response.request_focus();
                self.focus = false;
            }
            submit
        })
        .inner
    }
}

impl Message {
    fn show(&self, ui: &mut Ui, index: usize) {
        match self {
            Self::Question(text) => {
                Frame::NONE
                    .fill(style::SELECTION)
                    .corner_radius(12)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        style::caption(ui, "You");
                        ui.add(Label::new(text).wrap());
                    });
            }
            Self::Answer(text, lines, steps) => {
                style::card().inner_margin(12).show(ui, |ui| {
                    ui.label(RichText::new("CFO").color(style::ACCENT).strong());
                    ui.add(Label::new(text).wrap());
                    if !steps.is_empty() {
                        let count = steps.len();
                        let unit = if count == 1 { "step" } else { "steps" };
                        egui::CollapsingHeader::new(
                            RichText::new(format!("{count} {unit}"))
                                .small()
                                .color(style::MUTED),
                        )
                        .id_salt(("chat-steps", index))
                        .show(ui, |ui| {
                            for (i, step) in steps.iter().enumerate() {
                                let title = step.trim_end_matches('…');
                                style::caption(ui, &format!("{}. {title}", i + 1));
                            }
                        });
                    }
                    for line in lines {
                        ui.separator();
                        ui.add(Label::new(line).wrap());
                    }
                });
            }
            Self::Error(error) => {
                ui.add(Label::new(RichText::new(error).color(style::ERROR)).wrap());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Pos2, RawInput, Rect};
    use open_cfo_core::ai::{Provider, model_options};

    fn enter() -> Event {
        Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn enter_submits_only_the_focused_ready_composer_and_uses_local_context() {
        let ctx = Context::default();
        style::configure(&ctx);
        let mut chat = Chat::default();
        chat.toggle(&Store::open(":memory:").unwrap()).unwrap();
        let compose = |chat: &mut Chat, events: Vec<Event>| {
            let mut send = false;
            let mut output = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    send |= chat.composer(ui);
                },
            );
            output.textures_delta.clear();
            send
        };
        assert!(!compose(&mut chat, vec![]));
        assert!(!compose(&mut chat, vec![enter()]));
        assert!(compose(
            &mut chat,
            vec![Event::Text("Show GRAB".into()), enter()]
        ));
        let request = chat.request("2026-01", "SGD");
        assert_eq!(request.provider, "local");
        assert_eq!(request.model, "local");
        assert!(!request.share_summaries);
        assert_eq!(request.month, "2026-01");
        assert_eq!(request.currency, "SGD");
        assert_eq!(request.question, "Show GRAB");
        assert!(request.context.is_none());
        let (tx, rx) = mpsc::channel();
        chat.conversation.pending = Some(rx);
        assert!(!compose(
            &mut chat,
            vec![Event::Text("Move those to Dining".into()), enter()]
        ));
        tx.send(Update::Finished(Ok(Reply {
            text: "Matching transactions".into(),
            lines: vec!["GRAB".into()],
            context: Some("opaque".into()),
            proposal: None,
        })))
        .unwrap();
        chat.poll();
        assert!(compose(&mut chat, vec![enter()]));
        let request = chat.request("2026-01", "SGD");
        assert_eq!(request.question, "Move those to Dining");
        assert_eq!(request.context.as_deref(), Some("opaque"));
        assert!(chat.conversation.context.is_none());
        let (tx, rx) = mpsc::channel();
        chat.conversation.pending = Some(rx);
        chat.clear();
        assert!(tx.send(Update::Finished(Err("stale".into()))).is_err());
        assert!(chat.conversation.messages.is_empty());
    }

    #[test]
    fn chat_captures_effective_consent_and_discards_stale_proposals_when_it_changes() {
        let mut settings = Settings {
            provider: Provider::Ollama,
            chat_provider: Some(Provider::OpenAI),
            ..Default::default()
        };
        settings.openai.chat = model_options(Provider::OpenAI).chat[1].clone();
        let mut chat = Chat::default();
        chat.sync_settings(&settings, Mode::Enabled);
        chat.conversation.draft = MULTI_TOOL_PROMPT.into();
        let request = chat.request("2026-01", "SGD");
        assert_eq!(request.provider, "openai");
        assert_eq!(request.model, settings.openai.chat);
        assert!(!request.share_summaries);

        chat.conversation.proposal = Some("old proposal".into());
        chat.conversation.context = Some("old filter".into());
        chat.sync_settings(&settings, Mode::Enabled);
        assert!(chat.conversation.proposal.is_some());
        settings.share_summaries = true;
        chat.sync_settings(&settings, Mode::Enabled);
        assert!(chat.conversation.proposal.is_none());
        assert!(chat.conversation.messages.is_empty());
        chat.conversation.draft = MULTI_TOOL_PROMPT.into();
        let request = chat.request("2026-01", "SGD");
        assert!(request.context.is_none());
        assert!(request.share_summaries);

        let (tx, rx) = mpsc::channel();
        chat.conversation.pending = Some(rx);
        settings.share_summaries = false;
        chat.sync_settings(&settings, Mode::Enabled);
        assert!(tx.send(Update::Step("Reviewing tool results…")).is_err());
        assert!(!chat.share_summaries);
        settings.share_summaries = true;
        chat.sync_settings(&settings, Mode::Paused);
        assert_eq!(chat.provider, "local");
        assert!(!chat.share_summaries);
    }

    fn render(
        ctx: &Context,
        chat: &mut Chat,
        width: f32,
        events: Vec<Event>,
    ) -> (egui::FullOutput, Option<String>) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 540.0));
        let mut apply = None;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                apply = apply.take().or_else(|| chat.show(ui, "2026-01", "SGD"));
                assert!(ui.available_width() >= 920.0);
            },
        );
        output.textures_delta.clear();
        (output, apply)
    }

    fn visible(output: &egui::FullOutput, label: &str, width: f32) -> Pos2 {
        let panel = Rect::from_min_size(egui::pos2(width - WIDTH, 0.0), vec2(WIDTH, 540.0));
        for shape in &output.shapes {
            if let egui::Shape::Text(text) = &shape.shape
                && text.galley.text() == label
            {
                let bounds = text.visual_bounding_rect();
                assert!(
                    panel
                        .intersect(shape.clip_rect)
                        .expand(1.0)
                        .contains_rect(bounds),
                    "{label} clipped: {bounds:?}"
                );
                return bounds.center();
            }
        }
        panic!("Missing {label}");
    }

    fn click(pos: Pos2) -> Vec<Event> {
        let mut events = vec![Event::PointerMoved(pos)];
        for pressed in [true, false] {
            events.push(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        events
    }

    #[test]
    fn chat_notice_and_example_follow_the_active_model() {
        let ctx = Context::default();
        style::configure(&ctx);
        let mut chat = Chat {
            open: true,
            ..Default::default()
        };
        for (provider, share, notice) in [
            ("local", false, "Offline"),
            ("openai", false, "Only your question"),
            ("openai", true, "calculated summaries"),
            ("ollama", false, "matching transactions and PDF excerpts"),
        ] {
            chat.provider = provider;
            chat.share_summaries = share;
            let (out, _) = render(&ctx, &mut chat, 1292.0, vec![]);
            let contains = |label: &str| {
                out.shapes.iter().any(|shape| match &shape.shape {
                    egui::Shape::Text(text) => text.galley.text().contains(label),
                    _ => false,
                })
            };
            assert!(contains(notice), "Missing {notice}");
            assert!(contains("Spending by category this year"));
            assert!(contains("Search statements for ride sharing"));
            assert_eq!(contains(MULTI_TOOL_PROMPT), provider != "local");
        }
    }

    #[test]
    fn steps_are_live_then_collapsed_and_late_updates_are_discarded() {
        let ctx = Context::default();
        style::configure(&ctx);
        let mut chat = Chat {
            open: true,
            provider: "ollama",
            ..Default::default()
        };
        let width = 1292.0;
        let (tx, rx) = mpsc::channel();
        chat.conversation.draft = MULTI_TOOL_PROMPT.into();
        chat.request("2026-01", "SGD");
        chat.conversation.pending = Some(rx);
        let model = "Asking local Ollama to choose tools…";
        let first = "Comparing spending…";
        let second = "Checking for duplicate charges…";
        for step in [model, first] {
            tx.send(Update::Step(step)).unwrap();
            let (out, _) = render(&ctx, &mut chat, width, vec![]);
            visible(&out, step, width);
            assert!(chat.conversation.pending.is_some());
        }
        tx.send(Update::Step(second)).unwrap();
        tx.send(Update::Finished(Ok(Reply::default()))).unwrap();
        let (out, _) = render(&ctx, &mut chat, width, vec![]);
        let header = visible(&out, "3 steps", width);
        assert!(chat.conversation.pending.is_none());
        assert!(chat.conversation.steps.is_empty());
        render(&ctx, &mut chat, width, click(header));
        // Let the disclosure finish expanding in the simulated frames.
        for _ in 0..12 {
            render(&ctx, &mut chat, width, vec![]);
        }
        let (out, _) = render(&ctx, &mut chat, width, vec![]);
        visible(&out, "1. Asking local Ollama to choose tools", width);
        visible(&out, "2. Comparing spending", width);
        visible(&out, "3. Checking for duplicate charges", width);

        let (tx, rx) = mpsc::channel();
        chat.conversation.pending = Some(rx);
        tx.send(Update::Step(model)).unwrap();
        chat.poll();
        chat.clear();
        assert!(chat.conversation.steps.is_empty());
        assert!(tx.send(Update::Step(second)).is_err());
        assert!(tx.send(Update::Finished(Ok(Reply::default()))).is_err());
    }

    #[test]
    fn drawer_and_docked_panel_keep_actions_visible_and_require_explicit_apply() {
        for (width, choice) in [(920.0, "Cancel"), (1292.0, "Apply")] {
            let ctx = Context::default();
            style::configure(&ctx);
            let mut chat = Chat {
                open: true,
                provider: "ollama",
                model: "a".repeat(128),
                focus: true,
                ..Default::default()
            };
            // Allow the modal's initial invisible sizing pass.
            render(&ctx, &mut chat, width, vec![]);
            let (out, _) = render(&ctx, &mut chat, width, vec![]);
            for label in [
                "Ask CFO",
                "January 2026  ·  SGD",
                MULTI_TOOL_PROMPT,
                PROMPTS[0],
                "Send",
            ] {
                visible(&out, label, width);
            }
            assert!(ctx.memory(|m| m.has_focus(egui::Id::unique("ask-cfo-question"))));
            chat.conversation
                .messages
                .push(Message::Error("error".repeat(500)));
            let (out, _) = render(&ctx, &mut chat, width, vec![]);
            visible(&out, "Send", width);
            let line = |i| format!("{i} · {} → Travel", "GRAB".repeat(30));
            chat.conversation.messages = vec![Message::Answer(
                "Review these changes".into(),
                (1..=50).map(line).collect(),
                Vec::new(),
            )];
            chat.conversation.proposal = Some("opaque proposal".into());
            let (out, apply) = render(&ctx, &mut chat, width, vec![enter()]);
            assert!(apply.is_none());
            visible(&out, "Apply", width);
            visible(&out, "Cancel", width);
            let first = visible(&out, &line(1), width);
            render(
                &ctx,
                &mut chat,
                width,
                vec![
                    Event::PointerMoved(first),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Page,
                        delta: vec2(0.0, -1000.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            let (out, _) = render(&ctx, &mut chat, width, vec![]);
            visible(&out, &line(50), width);
            let pos = visible(&out, choice, width);
            let (_, apply) = render(&ctx, &mut chat, width, click(pos));
            assert_eq!(
                apply.as_deref(),
                (choice == "Apply").then_some("opaque proposal")
            );
            assert!(chat.conversation.proposal.is_none());
        }
    }
}
