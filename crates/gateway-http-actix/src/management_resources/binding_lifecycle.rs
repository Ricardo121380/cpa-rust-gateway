//! Protected exact-pair binding mutations.
use super::{
    BindingInput, BindingResponse, CredentialId, EndpointCredentialBindingConfiguration,
    EndpointId, ManagementOperationsError, ManagementResourceError, ManagementResourceHttpState,
    empty_with_revision, invalid_input, management_error, parse_json, principal, read_operations,
    revisioned_json, validate_binding_fields, write_context,
};
use actix_web::{HttpRequest, HttpResponse, http::StatusCode, web};

pub(super) async fn update(
    request: HttpRequest,
    path: web::Path<(String, String)>,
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
    let (endpoint, credential) = path.into_inner();
    let Ok(endpoint) = EndpointId::try_new(endpoint) else {
        return invalid_input();
    };
    let input: BindingInput = match parse_json(&body) {
        Ok(v) => v,
        Err(e) => return e,
    };
    if input.credential_id != credential {
        return invalid_input();
    }
    let Ok(credential) = CredentialId::try_new(credential) else {
        return invalid_input();
    };
    if let Err(e) = validate_binding_fields(&input) {
        return e;
    }
    let worker = state.clone();
    let result = read_operations(&state, move || {
        let mut service = worker
            .service
            .lock()
            .map_err(|_| ManagementOperationsError::SourceUnavailable)?;
        let endpoint = match service.get_endpoint(&context.version, &endpoint) {
            Ok(v) => v.into_parts().0,
            Err(e) => return Ok(Err(e)),
        };
        let binding = EndpointCredentialBindingConfiguration {
            endpoint_id: endpoint.id,
            upstream_id: endpoint.upstream_id,
            credential_id: credential,
            enabled: input.enabled,
            priority: input.priority,
            weight: input.weight,
            concurrency: input.concurrency,
        };
        Ok(service.update_endpoint_credential_binding(
            &actor,
            &context.version,
            context.revision,
            binding,
        ))
    })
    .await;
    match result {
        Ok(Ok(v)) => revisioned_json(StatusCode::OK, v, BindingResponse::from),
        Ok(Err(e)) => management_error(e),
        Err(e) => management_error(ManagementResourceError::from(e)),
    }
}

pub(super) async fn delete(
    request: HttpRequest,
    path: web::Path<(String, String)>,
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
    let (endpoint, credential) = path.into_inner();
    let Ok(endpoint) = EndpointId::try_new(endpoint) else {
        return invalid_input();
    };
    let Ok(credential) = CredentialId::try_new(credential) else {
        return invalid_input();
    };
    let worker = state.clone();
    let result = read_operations(&state, move || {
        let mut service = worker
            .service
            .lock()
            .map_err(|_| ManagementOperationsError::SourceUnavailable)?;
        Ok(service.delete_endpoint_credential_binding(
            &actor,
            &context.version,
            context.revision,
            &endpoint,
            &credential,
        ))
    })
    .await;
    match result {
        Ok(Ok(revision)) => empty_with_revision(revision),
        Ok(Err(e)) => management_error(e),
        Err(e) => management_error(ManagementResourceError::from(e)),
    }
}
