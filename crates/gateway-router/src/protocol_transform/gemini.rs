//! Gemini uses the existing reviewed text/tool control projection, then owns its native wire.
use super::{
    ProjectedProtocolRequest, ProtocolFormat, ProtocolTransformInput, ProtocolTransformRejection,
    RawExtensions, SnapshotTransformMode, project_protocol_request,
};

pub(super) fn project(
    input: ProtocolTransformInput<'_>,
) -> Result<ProjectedProtocolRequest, ProtocolTransformRejection> {
    if input.source == ProtocolFormat::GeminiGenerateContent {
        return Err(ProtocolTransformRejection::PairUnregistered);
    }
    match input.mode {
        SnapshotTransformMode::CanonicalBridge => {}
        SnapshotTransformMode::Passthrough => {
            return Err(ProtocolTransformRejection::PassthroughProtocolMismatch);
        }
        SnapshotTransformMode::Canonical => {
            return Err(ProtocolTransformRejection::CanonicalProtocolMismatch);
        }
        SnapshotTransformMode::LosslessBridge => {
            return Err(ProtocolTransformRejection::PairUnregistered);
        }
    }
    // Reuse common Chat-shaped text/tool controls without claiming that Gemini speaks Chat.
    // Only the explicitly normalized fields below cross into the Gemini provider.
    let normalized = project_protocol_request(ProtocolTransformInput {
        target: ProtocolFormat::OpenAiChatCompletions,
        mode: if input.source == ProtocolFormat::OpenAiChatCompletions {
            SnapshotTransformMode::Canonical
        } else {
            SnapshotTransformMode::CanonicalBridge
        },
        ..input
    })?;
    let ProjectedProtocolRequest::Canonical(mut request) = normalized else {
        return Err(ProtocolTransformRejection::UnknownRequestExtensions);
    };
    let mut fields = RawExtensions::default();
    for (name, value) in request.extensions.iter() {
        let field = name
            .strip_prefix("openai.chat.")
            .ok_or(ProtocolTransformRejection::UnknownRequestExtensions)?;
        if !matches!(
            field,
            "max_tokens"
                | "max_completion_tokens"
                | "temperature"
                | "top_p"
                | "stop"
                | "tool_choice"
                | "parallel_tool_calls"
        ) {
            return Err(ProtocolTransformRejection::UnknownRequestExtensions);
        }
        fields
            .try_insert(format!("gemini.{field}"), value.clone())
            .map_err(|_| ProtocolTransformRejection::UnknownRequestExtensions)?;
    }
    super::reject_nested_extensions_and_opaque(&request)?;
    request.extensions = fields;
    Ok(ProjectedProtocolRequest::Canonical(request))
}
