//! Authenticated recipes and one conditional, atomic connection write.
use super::{
    ManagementOperationsError, ManagementResourceError, ManagementResourceHttpState,
    management_error, parse_json, principal, read_operations, revisioned_json, write_context,
};
use actix_web::{
    HttpRequest, HttpResponse,
    http::{StatusCode, header},
    web,
};
use gateway_control::management_mutation_service::channel_presets::{
    CHANNEL_PRESETS, PresetConnectionInput,
};
use serde::Deserialize;
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectionInput {
    id: String,
    name: String,
    endpoint: String,
    api_key: String,
    upstream_model: String,
    public_model_name: String,
    access_group_id: Option<String>,
}

pub(super) async fn list() -> HttpResponse {
    HttpResponse::Ok()
        .insert_header((header::CACHE_CONTROL, "no-store"))
        .json(CHANNEL_PRESETS)
}

pub(super) async fn connect(
    request: HttpRequest,
    preset: web::Path<String>,
    body: web::Bytes,
    state: web::Data<ManagementResourceHttpState>,
) -> HttpResponse {
    let context = match write_context(&request) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let actor = match principal(&request) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let bytes = Zeroizing::new(body.to_vec());
    let input: ConnectionInput = match parse_json(&bytes) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let secret = Zeroizing::new(input.api_key);
    let worker = state.clone();
    let result = read_operations(&state, move || {
        let mut service = worker
            .service
            .lock()
            .map_err(|_| ManagementOperationsError::SourceUnavailable)?;
        Ok(service.create_preset_connection(
            &actor,
            &context.version,
            context.revision,
            &PresetConnectionInput {
                preset_id: &preset,
                endpoint: &input.endpoint,
                id: &input.id,
                name: &input.name,
                api_key: secret.as_bytes(),
                upstream_model: &input.upstream_model,
                public_model_name: &input.public_model_name,
                access_group_id: input.access_group_id.as_deref(),
            },
        ))
    })
    .await;
    match result {
        Ok(Ok(value)) => revisioned_json(StatusCode::CREATED, value, std::convert::identity),
        Ok(Err(error)) => management_error(error),
        Err(error) => management_error(ManagementResourceError::from(error)),
    }
}

pub(super) fn connection_error(error: &ManagementResourceError) -> HttpResponse {
    match error {
        ManagementResourceError::InvalidChannelPreset => super::error_response(
            StatusCode::BAD_REQUEST,
            "invalid_channel_preset",
            "Channel preset or connection input is invalid",
        ),
        ManagementResourceError::ChannelPresetConflict => super::error_response(
            StatusCode::CONFLICT,
            "channel_preset_conflict",
            "Connection identity or model name already exists",
        ),
        _ => super::internal_error(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthorizedInput {
    id: String,
    name: String,
    endpoint_id: String,
    credential_id: String,
    upstream_model: String,
    public_model_name: String,
    access_group_id: Option<String>,
}
pub(super) async fn connect_antigravity(
    request: HttpRequest,
    body: web::Bytes,
    state: web::Data<ManagementResourceHttpState>,
) -> HttpResponse {
    let context = match write_context(&request) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let actor = match principal(&request) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let input: AuthorizedInput = match parse_json(&body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let worker = state.clone();
    let result = read_operations(&state, move || {
        let mut service = worker.service.lock().map_err(|_| ManagementOperationsError::SourceUnavailable)?;
        Ok(service.connect_authorized_antigravity(&actor, &context.version, context.revision,
            &gateway_control::management_mutation_service::channel_presets::AuthorizedModelConnectionInput {
                id:&input.id, name:&input.name, endpoint_id:&input.endpoint_id, credential_id:&input.credential_id,
                upstream_model:&input.upstream_model, public_model_name:&input.public_model_name, access_group_id:input.access_group_id.as_deref(),
            }))
    }).await;
    match result {
        Ok(Ok(v)) => revisioned_json(StatusCode::CREATED, v, std::convert::identity),
        Ok(Err(e)) => management_error(e),
        Err(e) => management_error(e.into()),
    }
}
