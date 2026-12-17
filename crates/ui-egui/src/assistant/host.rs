//! Adapts the assistant's tool requests to VectorCraft's guarded control queue.
use std::sync::mpsc;
use std::time::{Duration, Instant};

use craft_ai_core::AiError;
use craft_ai_core::assistant::{Target, ToolCall, ToolDefinition};
use craft_ai_native::{Cancellation, ToolHost};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

use craft::automation::ControlRequest;
use craft::ui::runtime::windows::WindowHost;

use crate::VectorcraftApp;

/// Guarded UI-thread control transport supplied to an application-owned tool adapter.
pub trait AssistantControl: Send {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String>;
}
/// Creates the desktop tool adapter for one cancellable assistant turn.
pub type AssistantHostFactory = fn(Box<dyn AssistantControl>, Cancellation) -> Box<dyn ToolHost>;

pub(super) struct ForwardHost(pub Box<dyn ToolHost>);
impl ToolHost for ForwardHost {
    fn initial_read(&self) -> Option<(String, Value)> {
        self.0.initial_read()
    }
    fn tools(&mut self, target: &Target, cancel: &Cancellation) -> Result<Vec<ToolDefinition>, AiError> {
        self.0.tools(target, cancel)
    }
    fn call(&mut self, target: &Target, call: &ToolCall, cancel: &Cancellation) -> Result<Value, AiError> {
        self.0.call(target, call, cancel)
    }
}

pub(super) struct Pending {
    request: ControlRequest,
    cancel: Cancellation,
    expires: Instant,
}

/// The document window, panel and turn a request of the assistant was authorized for.
#[derive(Clone)]
pub(crate) struct Binding {
    window: Option<(u64, u32)>,
    epoch: u64,
    views_generation: u64,
    cancel: Cancellation,
}

impl Binding {
    /// Whether the request may still run: an error says what changed.
    pub(crate) fn check(&self, app: &VectorcraftApp) -> Result<(), &'static str> {
        if self.cancel.is_cancelled() {
            return Err("assistant request was cancelled before execution");
        }
        if self.epoch != app.assistant.epoch {
            return Err("the assistant panel was closed or reopened; the request was not run");
        }
        if self.views_generation != app.canvas.windows.views.generation {
            return Err("the assistant's document views changed; close and reopen the panel");
        }
        if self.window != current_window(app) {
            return Err("the assistant's document window changed; start a new turn");
        }
        Ok(())
    }
}

/// The document window in front: its document's uid and its view's number.
fn current_window(app: &VectorcraftApp) -> Option<(u64, u32)> {
    crate::doc_windows::current(app).and_then(|(index, view)| app.session.documents().get(index).map(|doc| (doc.uid, view)))
}

/// The running turn's next request, claimed: a caller that gave up waiting has cancelled it.
pub(crate) fn next_request(app: &mut VectorcraftApp) -> Option<(ControlRequest, Option<Binding>)> {
    while let Some((request, binding)) = app.assistant.queue.pop_front() {
        if request.dispatch.start() {
            return Some((request, Some(binding)));
        }
    }
    None
}

/// Takes the assistant's injected input back when its window, panel or turn is gone before a pass took all of it.
pub(crate) fn withdraw_stale_input(app: &mut VectorcraftApp, host: &WindowHost) {
    let Some(binding) = app.assistant.input.take() else { return };
    if host.injected_idle() {
        return;
    }
    match binding.check(app) {
        Ok(()) => app.assistant.input = Some(binding),
        Err(why) => {
            if let Some(channel) = app.channel.as_mut() {
                channel.cancel_input(host, &format!("{why}; earlier steps may have completed, so inspect before retrying"));
            }
        }
    }
}

pub(super) struct Guard {
    target: Target,
    window: Option<(u64, u32)>,
    epoch: u64,
    views_generation: u64,
}

impl Guard {
    pub(super) fn new(app: &VectorcraftApp, _prompt: String, _files: Vec<String>) -> Result<Self, String> {
        let window = app.assistant.window.ok_or("Open the assistant on the document window before starting a turn")?;
        if current_window(app) != window || app.canvas.windows.views.generation != app.assistant.views_generation {
            return Err("The assistant's document window changed; close and reopen the panel".into());
        }
        let target = Target {
            id: window.map_or_else(String::new, |(uid, view)| format!("{uid}:{view}")),
            revision: app.session.active().map_or(0, |doc| doc.revision),
        };
        Ok(Self { target, window, epoch: app.assistant.epoch, views_generation: app.assistant.views_generation })
    }
    pub(super) fn target(&self) -> Target {
        self.target.clone()
    }
}

pub(super) struct AppBackend {
    pub(super) sender: mpsc::Sender<Pending>,
    pub(super) cancel: Cancellation,
    pub(super) wake: egui::Context,
    pub(super) timeout: Duration,
}

impl AssistantControl for AppBackend {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.cancel.check().map_err(|error| error.to_string())?;
        if matches!(method, "ui.key" | "ui.text") {
            return Err("Assistant keyboard input is unavailable until panel focus can be isolated; use document commands.".into());
        }
        if matches!(method, "engine.execute" | "ui.menu.invoke" | "command")
            && params.get("command").or_else(|| params.get("id")).and_then(Value::as_str).is_some_and(|id| id.starts_with("ui.assistant"))
        {
            return Err("The assistant cannot control its own panel.".into());
        }
        let expires = Instant::now().checked_add(self.timeout).ok_or("assistant timeout is too large")?;
        let (request, receive) = ControlRequest::new(method, params);
        let claim = request.dispatch.clone();
        self.sender.send(Pending { request, cancel: self.cancel.clone(), expires }).map_err(|_| {
            self.cancel.cancel();
            "the app stopped answering; the operation will not be replayed".to_owned()
        })?;
        self.wake.request_repaint();
        loop {
            if self.cancel.is_cancelled() {
                let _ = claim.give_up();
                return Err("assistant operation cancelled; inspect completed actions before continuing".into());
            }
            match receive.recv_timeout(Duration::from_millis(25)) {
                Ok(response) => {
                    return if response.get("ok").and_then(Value::as_bool) == Some(true) {
                        Ok(response.get("result").cloned().unwrap_or(Value::Null))
                    } else {
                        Err(response.get("error").and_then(Value::as_str).unwrap_or("unknown error").to_owned())
                    };
                }
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < expires => {}
                _ => {
                    let _ = claim.give_up();
                    self.cancel.cancel();
                    return Err("the app response is unavailable; the operation outcome is unknown and will not be replayed".into());
                }
            }
        }
    }
}

pub(super) fn dispatch(app: &mut VectorcraftApp, _ctx: &egui::Context, guard: &mut Guard, pending: Pending) {
    if pending.cancel.is_cancelled() || Instant::now() >= pending.expires {
        let _ = pending.request.dispatch.give_up();
        return;
    }
    let binding = Binding { window: guard.window, epoch: guard.epoch, views_generation: guard.views_generation, cancel: pending.cancel };
    app.assistant.queue.push_back((pending.request, binding));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assistant_keyboard_input_fails_closed() {
        let (sender, pending) = mpsc::channel();
        let mut backend = AppBackend { sender, cancel: Cancellation::new(), wake: egui::Context::default(), timeout: Duration::from_secs(1) };
        for method in ["ui.key", "ui.text"] {
            let error = backend.call(method, json!({})).unwrap_err();
            assert!(error.contains("focus can be isolated"));
        }
        assert!(pending.try_recv().is_err());
    }

    #[test]
    fn assistant_cannot_control_its_panel_through_a_generic_command() {
        let (sender, pending) = mpsc::channel();
        let mut backend = AppBackend { sender, cancel: Cancellation::new(), wake: egui::Context::default(), timeout: Duration::from_secs(1) };
        let error = backend.call("engine.execute", json!({"command":"ui.assistant.send","params":{"text":"again"}})).unwrap_err();
        assert!(error.contains("cannot control its own panel"));
        assert!(pending.try_recv().is_err());
    }

    fn opened() -> VectorcraftApp {
        let mut app = VectorcraftApp::new(vectorcraft_engine::Session::new(), crate::Services::default());
        app.enable_shared_assistant();
        app.run("file.new", json!({"width": 200, "height": 200})).unwrap();
        app
    }

    /// Queues one request of a turn started now, as the turn's worker sends it.
    fn queue(app: &mut VectorcraftApp, method: &str, params: Value) -> (mpsc::Receiver<Value>, Cancellation) {
        let mut guard = Guard::new(app, String::new(), vec![]).unwrap();
        let (request, reply) = ControlRequest::new(method, params);
        let cancel = Cancellation::new();
        let pending = Pending { request, cancel: cancel.clone(), expires: Instant::now() + Duration::from_secs(10) };
        dispatch(app, &crate::testing::ui_context(), &mut guard, pending);
        (reply, cancel)
    }

    fn draw(app: &mut VectorcraftApp) -> (mpsc::Receiver<Value>, Cancellation) {
        queue(app, "engine.execute", json!({"command": "shape.rectangle", "params": {"x": 1, "y": 1, "width": 10, "height": 10}}))
    }

    #[test]
    fn a_request_runs_only_in_the_window_panel_and_turn_it_was_authorized_for() {
        type Change = fn(&mut VectorcraftApp, &Cancellation);
        let cases: [(&str, Change); 4] = [
            ("views changed", |app, _| {
                app.run("window.newWindow", json!({})).unwrap();
            }),
            ("window changed", |app, _| {
                app.run("file.new", json!({"width": 50, "height": 50})).unwrap();
            }),
            ("closed or reopened", |app, _| {
                crate::assistant::set_open(app, false);
                crate::assistant::set_open(app, true);
            }),
            ("cancelled", |_, cancel| cancel.cancel()),
        ];
        let ctx = crate::testing::ui_context();
        for (why, change) in cases {
            let mut app = opened();
            crate::assistant::set_open(&mut app, true);
            let (reply, cancel) = draw(&mut app);
            change(&mut app, &cancel);
            let before = app.session.active().unwrap().revision;
            app.run_control(&ctx);
            let result = reply.try_recv().unwrap();
            assert_eq!(result["ok"], false, "{why}: {result}");
            assert!(result["error"].as_str().unwrap().contains(why), "{why}: {result}");
            assert_eq!(app.session.active().unwrap().revision, before, "{why}: nothing was drawn");
        }
        let mut app = opened();
        crate::assistant::set_open(&mut app, true);
        let (reply, _) = draw(&mut app);
        app.run_control(&ctx);
        assert_eq!(reply.try_recv().unwrap()["ok"], true, "an unchanged window takes it");
    }

    /// Turning agents off drops the control server's channel (`agents::sync`); the assistant keeps one of its own.
    #[test]
    fn a_request_is_still_answered_after_agents_are_turned_off() {
        let mut app = opened();
        crate::assistant::set_open(&mut app, true);
        app.channel = None;
        crate::assistant::keep_channel(&mut app);
        let (reply, _) = draw(&mut app);
        app.run_control(&crate::testing::ui_context());
        assert_eq!(reply.try_recv().unwrap()["ok"], true);
    }

    #[test]
    fn a_request_its_caller_gave_up_never_runs() {
        let mut app = opened();
        crate::assistant::set_open(&mut app, true);
        let mut guard = Guard::new(&app, String::new(), vec![]).unwrap();
        let (request, reply) =
            ControlRequest::new("engine.execute", json!({"command": "shape.rectangle", "params": {"x": 1, "y": 1, "width": 10, "height": 10}}));
        let claim = request.dispatch.clone();
        let pending = Pending { request, cancel: Cancellation::new(), expires: Instant::now() + Duration::from_secs(10) };
        dispatch(&mut app, &crate::testing::ui_context(), &mut guard, pending);
        let _ = claim.give_up();
        let before = app.session.active().unwrap().revision;
        app.run_control(&crate::testing::ui_context());
        assert!(reply.try_recv().is_err());
        assert_eq!(app.session.active().unwrap().revision, before);
    }

    /// Injected input answers only once a pass took it, and is withdrawn when the turn's window changes first.
    #[test]
    fn injected_input_is_withdrawn_when_its_window_changes_before_a_pass_takes_it() {
        let ctx = crate::testing::ui_context();
        let mut app = opened();
        crate::assistant::set_open(&mut app, true);
        let (reply, _) = queue(&mut app, "ui.key", json!({"key": "B"}));
        app.run_control(&ctx);
        let early = reply.try_recv();
        assert_eq!(early, Err(mpsc::TryRecvError::Empty), "success waits for delivery");
        assert!(!WindowHost::of(&ctx).injected_idle());
        app.run("window.newWindow", json!({})).unwrap();
        app.run_control(&ctx);
        assert!(WindowHost::of(&ctx).injected_idle(), "the old window's input must not reach the new one");
        let result = reply.try_recv().unwrap();
        assert_eq!(result["ok"], false, "{result}");
        assert!(result["error"].as_str().unwrap().contains("cancelled"), "{result}");
    }
}
