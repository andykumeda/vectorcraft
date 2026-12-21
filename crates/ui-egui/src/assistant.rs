//! Shared assistant panel and its opt-in live-tool bridge.
use crate::VectorcraftApp;
#[cfg(not(target_arch = "wasm32"))]
use craft_assistant_ui::assistant::State;
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use serde_json::json;

#[cfg(not(target_arch = "wasm32"))]
mod host;
#[cfg(not(target_arch = "wasm32"))]
pub use host::{AssistantControl, AssistantHostFactory};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use host::{Binding, next_request, withdraw_stale_input};
#[cfg(not(target_arch = "wasm32"))]
mod remote;

/// Why the app stays open while the assistant has work that closing would lose.
pub(crate) const BUSY: &str = "Finish or save the assistant's draft and stop active work before quitting.";

/// The web build has no assistant, so nothing binds a request.
#[cfg(target_arch = "wasm32")]
pub(crate) enum Binding {}

#[cfg(target_arch = "wasm32")]
pub(crate) fn next_request(_: &mut VectorcraftApp) -> Option<(craft::automation::ControlRequest, Option<Binding>)> {
    None
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn withdraw_stale_input(_: &mut VectorcraftApp, _: &craft::ui::runtime::windows::WindowHost) {}

#[derive(Default)]
pub(crate) struct Assistant {
    /// Requests of the running turn, for the app's control loop.
    #[cfg(not(target_arch = "wasm32"))]
    queue: std::collections::VecDeque<(craft::automation::ControlRequest, Binding)>,
    /// What binds the request the control loop holds back, when it is the assistant's.
    pub deferred: Option<Binding>,
    /// What binds the assistant's injected input until a pass has taken all of it.
    pub input: Option<Binding>,
    pub open: bool,
    pub window: Option<Option<(u64, u32)>>,
    pub epoch: u64,
    pub views_generation: u64,
    #[cfg(not(target_arch = "wasm32"))]
    pub widget: State,
    pub ctx: Option<egui::Context>,
    #[cfg(not(target_arch = "wasm32"))]
    remote: remote::Remote,
    pub enabled: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub host_factory: Option<AssistantHostFactory>,
}

impl Drop for Assistant {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.remote.cancel();
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn protocol() -> u32 {
    craft_assistant::config::compatibility().protocol
}

#[cfg(not(target_arch = "wasm32"))]
impl VectorcraftApp {
    pub fn set_assistant_host_factory(&mut self, factory: AssistantHostFactory) {
        self.assistant.host_factory = Some(factory);
    }

    pub fn enable_shared_assistant(&mut self) {
        self.assistant.enabled = true;
        self.assistant.remote.enabled = true;
        self.assistant.widget.available = true;
        self.leave_updates_to_the_launcher();
        keep_channel(self);
    }
}

/// Gives the window a control channel when it has none: the control loop answers the assistant's requests too. Without
/// a control server (agents off, or turned off while the app runs) nothing else sends on it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn keep_channel(app: &mut VectorcraftApp) {
    if app.channel.is_none() && app.assistant.remote.enabled {
        app.channel = Some(craft::automation::ControlChannel::new(std::sync::mpsc::channel().1));
        // The request held back, if any, went with the old channel.
        app.assistant.deferred = None;
        app.assistant.input = None;
    }
}

/// Keep the helper surface wide enough for its header and composer, even before it paints.
pub(crate) fn panel() -> egui::Panel {
    egui::Panel::right("shared_assistant").resizable(true).min_size(280.0).default_size(340.0)
}

pub(crate) fn set_open(app: &mut VectorcraftApp, open: bool) {
    if open && !app.assistant.open {
        app.assistant.epoch = app.assistant.epoch.saturating_add(1);
        app.assistant.views_generation = app.canvas.windows.views.generation;
        app.assistant.window =
            Some(crate::doc_windows::current(app).and_then(|(index, view)| app.session.documents().get(index).map(|doc| (doc.uid, view))));
    } else if !open && app.assistant.open {
        #[cfg(not(target_arch = "wasm32"))]
        if !restart_safe(app) {
            app.assistant.widget.error = Some("Finish or save the assistant's draft and stop active work before closing it.".into());
            return;
        }
        app.assistant.epoch = app.assistant.epoch.saturating_add(1);
        app.assistant.window = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            app.assistant.remote.cancel();
            app.assistant.remote = remote::Remote::default();
            app.assistant.remote.enabled = app.assistant.enabled;
        }
    }
    app.assistant.open = open;
}

pub(crate) fn poll(app: &mut VectorcraftApp, ctx: &egui::Context) {
    app.assistant.ctx = Some(ctx.clone());
    #[cfg(not(target_arch = "wasm32"))]
    if app.assistant.enabled {
        remote::poll(app, ctx);
    }
}

pub(crate) fn show(app: &mut VectorcraftApp, ui: &mut egui::Ui) {
    #[cfg(not(target_arch = "wasm32"))]
    if app.assistant.enabled {
        remote::show(app, ui, false);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, ui);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn restart_safe(app: &VectorcraftApp) -> bool {
    app.assistant.remote.restart_safe(!app.assistant.widget.busy && !app.assistant.widget.settings.busy)
}

pub(crate) fn owns_keyboard(app: &VectorcraftApp) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.assistant.open && app.assistant.remote.owns_keyboard()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = app;
        false
    }
}

pub(crate) fn can_close(app: &VectorcraftApp) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        !app.assistant.enabled || restart_safe(app)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = app;
        true
    }
}

pub(crate) fn command(app: &mut VectorcraftApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if !id.starts_with("ui.assistant") {
        return None;
    }
    if !app.assistant.enabled {
        return Some(Err("The assistant is not enabled in this build.".into()));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(object) = params.as_object() else {
            return Some(Err("Assistant parameters must be an object.".into()));
        };
        let allowed = match id {
            "ui.assistant" => Some("value"),
            "ui.assistant.send" => Some("text"),
            _ => None,
        };
        if object.keys().any(|key| Some(key.as_str()) != allowed) {
            return Some(Err("Unknown assistant parameter.".into()));
        }
        if id == "ui.assistant" && object.get("value").is_some_and(|value| !value.is_boolean()) {
            return Some(Err("Assistant value must be a boolean.".into()));
        }
        let result = match id {
            "ui.assistant" => {
                let open = params.get("value").and_then(Value::as_bool).unwrap_or(!app.assistant.open);
                set_open(app, open);
                Ok(json!({"open": app.assistant.open}))
            }
            "ui.assistant.send" => params
                .get("text")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "give a nonempty text prompt".to_string())
                .and_then(|text| remote::action(app, craft_assistant_ui::assistant::Action::Send(text.to_owned())))
                .map(|()| json!({"accepted": true})),
            "ui.assistant.status" => Ok(json!({"open": app.assistant.open, "busy": app.assistant.widget.busy, "error": app.assistant.widget.error})),
            "ui.assistant.stop" => remote::action(app, craft_assistant_ui::assistant::Action::Stop).map(|()| json!({"accepted": true})),
            "ui.assistant.updateCheck" | "ui.assistant.updateInstall" | "ui.assistant.updateStatus" | "ui.assistant.reloadComponent" => {
                remote::service_command(app, id)
            }
            _ => Err("Unknown assistant command".into()),
        };
        Some(result)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, params);
        Some(Err("The assistant is available in the desktop app.".into()))
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    #[test]
    fn assistant_panel_keeps_a_usable_width_when_content_is_initially_small() {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
            |ui, rect: &mut Option<egui::Rect>| {
                *rect = Some(
                    panel()
                        .show(ui, |ui| {
                            ui.label("Loading");
                        })
                        .response
                        .rect,
                );
            },
            None,
        );
        h.run_steps(3);
        let rect = h.state().expect("panel drawn");
        assert!(rect.width() >= 280.0, "panel width {}", rect.width());
        assert!(rect.right() <= 1200.0, "panel extends beyond the window: {rect:?}");
    }

    #[test]
    fn closing_a_busy_assistant_preserves_the_panel() {
        let mut app = VectorcraftApp::new(vectorcraft_engine::Session::new(), crate::Services::default());
        app.enable_shared_assistant();
        set_open(&mut app, true);
        app.assistant.widget.busy = true;
        set_open(&mut app, false);
        assert!(app.assistant.open);
        assert!(app.assistant.widget.error.is_some());
    }
}
