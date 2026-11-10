//! Desktop adapter using the same MCP catalog and dispatch as external clients.
use craft_ai_core::assistant::{Target, ToolCall, ToolDefinition};
use craft_ai_core::{AiError, ErrorKind};
use craft_ai_native::{Cancellation, ToolHost};
use serde_json::{Value, json};
use vectorcraft_mcp::{Backend, Server};
use vectorcraft_ui_egui::AssistantControl;

struct BackendAdapter(Box<dyn AssistantControl>);
impl Backend for BackendAdapter {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.0.call(method, params)
    }
    fn has_ui(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        "connected to the VectorCraft app".into()
    }
}

pub(crate) fn make_host(control: Box<dyn AssistantControl>, cancel: Cancellation) -> Box<dyn ToolHost> {
    Box::new(McpHost::new(control, cancel))
}

struct McpHost {
    server: Server,
    cancel: Cancellation,
}
impl McpHost {
    fn new(control: Box<dyn AssistantControl>, cancel: Cancellation) -> Self {
        let mut server = Server::new(Box::new(BackendAdapter(control)));
        let _ = server.handle(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":vectorcraft_mcp::PROTOCOL_VERSION,"capabilities":{},"clientInfo":{"name":"craft-assistant","version":"1"}}}));
        let _ = server.handle(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        Self { server, cancel }
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value, AiError> {
        let response = self
            .server
            .handle(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
            .ok_or_else(|| AiError::invalid("the MCP server did not return a response"))?;
        if let Some(error) = response.get("error") {
            return Err(AiError::invalid(error.get("message").and_then(Value::as_str).unwrap_or("MCP request failed")));
        }
        response.get("result").cloned().ok_or_else(|| AiError::invalid("the MCP server returned an invalid response"))
    }
}
impl ToolHost for McpHost {
    fn tools(&mut self, _target: &Target, cancel: &Cancellation) -> Result<Vec<ToolDefinition>, AiError> {
        cancel.check()?;
        let listed = self.request("tools/list", json!({}))?;
        listed
            .get("tools")
            .and_then(Value::as_array)
            .ok_or_else(|| AiError::invalid("invalid MCP tool catalog"))?
            .iter()
            .filter(|tool| !matches!(tool.get("name").and_then(Value::as_str), Some("assistant_control" | "press_key" | "type_text")))
            .map(ToolDefinition::from_mcp)
            .collect()
    }
    fn call(&mut self, _target: &Target, call: &ToolCall, cancel: &Cancellation) -> Result<Value, AiError> {
        cancel.check()?;
        self.cancel.check()?;
        if call.name == "assistant_control" {
            return Err(AiError::invalid("The assistant cannot control its own panel."));
        }
        let result = self.request("tools/call", json!({"name":call.name,"arguments":call.arguments}));
        if self.cancel.is_cancelled() {
            return Err(AiError::new(ErrorKind::Network, "The app operation was interrupted. Inspect completed actions; nothing will be replayed."));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Recording(Arc<Mutex<Vec<String>>>);
    impl AssistantControl for Recording {
        fn call(&mut self, method: &str, _params: Value) -> Result<Value, String> {
            self.0.lock().unwrap().push(method.to_owned());
            Ok(json!({"sentinel": true}))
        }
    }

    #[test]
    fn desktop_host_reuses_mcp_catalog_and_dispatch_and_honours_cancellation() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let cancel = Cancellation::new();
        let mut host = make_host(Box::new(Recording(seen.clone())), cancel.clone());
        let target = Target { id: "synthetic".into(), revision: 1 };
        let tools = host.tools(&target, &cancel).unwrap();
        let expected: Vec<_> = vectorcraft_mcp::tool_definitions()
            .into_iter()
            .filter(|item| !matches!(item.get("name").and_then(Value::as_str), Some("assistant_control" | "press_key" | "type_text")))
            .map(|item| ToolDefinition::from_mcp(&item).unwrap())
            .collect();
        assert_eq!(tools, expected);
        let call = ToolCall { id: "one".into(), name: "inspect_document".into(), arguments: json!({}) };
        host.call(&target, &call, &cancel).unwrap();
        assert_eq!(&*seen.lock().unwrap(), &["document.inspect"]);
        let forbidden = ToolCall { name: "assistant_control".into(), ..call.clone() };
        assert!(host.call(&target, &forbidden, &cancel).is_err());
        cancel.cancel();
        assert!(host.call(&target, &call, &cancel).is_err());
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}
