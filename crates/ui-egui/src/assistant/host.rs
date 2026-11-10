//! Adapts the assistant's tool requests to VectorCraft's guarded control queue.
use std::sync::mpsc;
use std::time::{Duration, Instant};

use craft_ai_core::AiError;
use craft_ai_core::assistant::{Target, ToolCall, ToolDefinition};
use craft_ai_native::{Cancellation, ToolHost};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

use crate::{ControlRequest, VectorcraftApp};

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

pub(super) struct Guard {
    target: Target,
    window: Option<(u64, u32)>,
    epoch: u64,
    views_generation: u64,
}

impl Guard {
    pub(super) fn new(app: &VectorcraftApp, _prompt: String, _files: Vec<String>) -> Result<Self, String> {
        let window = app.assistant.window.ok_or("Open the assistant on the document window before starting a turn")?;
        let current = crate::doc_windows::current(app).and_then(|(index, view)| app.session.documents().get(index).map(|doc| (doc.uid, view)));
        if current != window || app.canvas.windows.views.generation != app.assistant.views_generation {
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
        let ticket = request.ticket();
        self.sender.send(Pending { request, cancel: self.cancel.clone(), expires }).map_err(|_| {
            self.cancel.cancel();
            "the app stopped answering; the operation will not be replayed".to_owned()
        })?;
        self.wake.request_repaint();
        loop {
            if self.cancel.is_cancelled() {
                ticket.give_up();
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
                    ticket.give_up();
                    self.cancel.cancel();
                    return Err("the app response is unavailable; the operation outcome is unknown and will not be replayed".into());
                }
            }
        }
    }
}

pub(super) fn dispatch(app: &mut VectorcraftApp, _ctx: &egui::Context, guard: &mut Guard, mut pending: Pending) {
    if pending.cancel.is_cancelled() || Instant::now() >= pending.expires {
        pending.request.ticket().give_up();
        return;
    }
    pending.request.assistant_window = Some(guard.window);
    pending.request.assistant_epoch = Some(guard.epoch);
    pending.request.assistant_views_generation = Some(guard.views_generation);
    pending.request.assistant_cancel = Some(pending.cancel.clone());
    if app.assistant_control_tx.send(pending.request).is_err() {
        pending.cancel.cancel();
    }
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
}
