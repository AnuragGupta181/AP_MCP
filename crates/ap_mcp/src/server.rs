//! The MCP side of the server: turns skills into tools and tool calls into skill calls.

use std::sync::Arc;

use ap_mcp_core::{
    Profile, Safety, SafetyClass, SkillContext, SkillError, SkillOutput, SkillRegistry,
    ToolDescriptor,
};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData as McpError, ServerHandler};
use serde_json::Value;

const SERVER_NAME: &str = "ap_mcp";

const COMMON_INSTRUCTIONS: &str = "ap_mcp connects to ArduPilot vehicles over MAVLink. Call \
    get_vehicle_state before describing a vehicle; do not guess. If link_ok is false, tell the \
    user the data is stale. When more than one vehicle is connected, call list_vehicles and \
    pass system_id to every tool. Altitudes are in metres; alt_rel_m is height above home.";

/// What the host model is told about this server when it connects.
pub fn instructions(safety: &Safety) -> String {
    let limits = &safety.limits;
    let role = match safety.profile {
        Profile::Readonly => "This server is running in the read-only profile: it can report \
            vehicle state, health, status messages, parameters and missions, and cannot arm, move or \
            configure a vehicle."
            .to_owned(),
        Profile::Flight => {
            let vehicles = if safety.allow_real_vehicle {
                "Real vehicles may be commanded: confirm with the user before any tool that \
                 arms, moves or configures one."
            } else {
                "Tools that arm, move or configure only work on a simulated vehicle; on real \
                 hardware they are refused."
            };
            format!(
                "This server is running in the flight profile. {vehicles} Every such tool \
                 returns the state measured afterwards: report that, not what was asked for. \
                 The server refuses heights above {} m, positions more than {} m from the \
                 start point and speeds above {} m/s; do not retry a refused request with \
                 different numbers unless the user asks. Call get_health_summary before arming, \
                 and wait_until to wait for a change such as a landing. If the user says \
                 stop, call hold.",
                limits.max_altitude_m, limits.max_distance_m, limits.max_speed_m_s
            )
        }
    };
    format!("{COMMON_INSTRUCTIONS} {role}")
}

/// The MCP server: a skill registry and what its skills run with.
#[derive(Clone)]
pub struct ApMcpServer {
    registry: Arc<SkillRegistry>,
    ctx: SkillContext,
}

impl ApMcpServer {
    /// A server offering `registry`'s skills, run with `ctx`.
    pub fn new(registry: SkillRegistry, ctx: SkillContext) -> Self {
        Self {
            registry: Arc::new(registry),
            ctx,
        }
    }
}

fn to_tool(descriptor: &ToolDescriptor) -> Tool {
    let info = &descriptor.info;
    // Hosts use these to decide which calls to ask the user about.
    let annotations = match info.class {
        SafetyClass::Read => ToolAnnotations::new().read_only(true),
        SafetyClass::Connect | SafetyClass::Deescalate => {
            ToolAnnotations::new().read_only(false).destructive(false)
        }
        SafetyClass::Actuate | SafetyClass::Configure => {
            ToolAnnotations::new().read_only(false).destructive(true)
        }
    };
    Tool::new(info.name, info.description, descriptor.input_schema.clone()).annotate(annotations)
}

fn success_result(output: SkillOutput) -> CallToolResult {
    // MCP only carries structured content that is a JSON object.
    let data = match output.data {
        data @ Value::Object(_) => data,
        other => serde_json::json!({ "result": other }),
    };
    // Some hosts show the model only the text, so the data goes there too.
    let content = vec![
        ContentBlock::text(output.summary),
        ContentBlock::text(data.to_string()),
    ];
    let mut result = CallToolResult::success(content);
    result.structured_content = Some(data);
    result
}

impl ServerHandler for ApMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions(&self.ctx.safety))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let tools = self
            .registry
            .tools(self.ctx.safety.profile, self.ctx.backend.capabilities())
            .into_iter()
            .map(to_tool)
            .collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let args = request.arguments.map_or(Value::Null, Value::Object);
        let result = match self.registry.call(&request.name, &self.ctx, args).await {
            Ok(output) => success_result(output),
            Err(error @ SkillError::Unknown(_)) => {
                return Err(McpError::invalid_params(error.to_string(), None));
            }
            // The model can read these and react, so they are results, not protocol failures.
            Err(error) => {
                tracing::debug!("tool {} failed: {error}", request.name);
                CallToolResult::error(vec![ContentBlock::text(error.to_string())])
            }
        };
        Ok(CallToolResponse::Complete(result))
    }
}
