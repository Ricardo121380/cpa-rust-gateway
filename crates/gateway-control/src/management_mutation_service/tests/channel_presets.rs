use super::*;
use crate::management_mutation_service::channel_presets::{CHANNEL_PRESETS, PresetConnectionInput};

fn input<'a>(preset: &'a str, endpoint: &'a str) -> PresetConnectionInput<'a> {
    PresetConnectionInput {
        preset_id: preset,
        endpoint,
        id: "supplier",
        name: "Example supplier",
        api_key: b"synthetic-preset-key",
        upstream_model: "upstream-model",
        public_model_name: "public-model",
        access_group_id: None,
    }
}

#[test]
fn preset_connections_build_complete_sealed_graphs_with_one_revision() -> TestResult {
    for preset in CHANNEL_PRESETS {
        for endpoint in preset.endpoints {
            let (mut service, version, actor) = test_service()?;
            let receipt = service.create_preset_connection(
                &actor,
                &version,
                ConfigRevision::initial(),
                &input(preset.id, endpoint.id),
            )?;
            assert_eq!(receipt.revision().as_i64(), 1);
            let graph = service.configuration(&version)?;
            assert_eq!(graph.upstreams.len(), 1);
            assert_eq!(graph.endpoints.len(), 1);
            assert_eq!(graph.credentials.len(), 1);
            assert_eq!(graph.endpoint_credential_bindings.len(), 1);
            assert_eq!(graph.public_models.len(), 1);
            assert_eq!(graph.model_routes.len(), 1);
            assert_eq!(graph.route_candidates.len(), 1);
            assert_eq!(graph.access_groups.len(), 1);
            assert_eq!(graph.access_group_routes.len(), 1);
            assert_eq!(graph.endpoints[0].base_url, endpoint.base_url);
            assert_eq!(graph.endpoints[0].inference_path, endpoint.inference_path);
            assert_eq!(graph.endpoints[0].adapter_id, endpoint.adapter_id);
            assert_eq!(graph.route_candidates[0].endpoint_id, graph.endpoints[0].id);
            assert_eq!(
                graph.access_group_routes[0].route_id,
                graph.model_routes[0].id
            );
            assert!(graph.client_keys.is_empty());
            assert_eq!(graph.version.status, ConfigVersionStatus::Draft);
            let profiles = std::collections::BTreeMap::from([(
                endpoint.adapter_id.to_owned(),
                gateway_catalog::CapabilitySet::empty(),
            )]);
            crate::route_compiler::RouteCompiler::with_adapter_capabilities(
                gateway_catalog::CatalogView::default(),
                profiles,
            )
            .compile(&graph)?;
            let aad = crate::control_plane_service::credential_associated_data(
                &version,
                &graph.credentials[0].id,
                &graph.upstreams[0].id,
            )?;
            let opened = service
                .secret_store
                .open(&graph.credentials[0].encrypted_secret, &aad)?;
            assert_eq!(opened.as_bytes(), b"synthetic-preset-key");
            let response = serde_json::to_string(receipt.value())?;
            assert!(!response.contains("synthetic-preset-key"));
            let events = service.resource_audit_events()?;
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].action(), "channel_preset_connected");
        }
    }
    Ok(())
}

#[test]
fn preset_invalid_conflicting_and_stale_inputs_leave_graph_unchanged() -> TestResult {
    let (mut service, version, actor) = test_service()?;
    for (preset, endpoint) in [
        ("typesafe", "messages"),
        ("opencode-go", "responses"),
        ("missing", "chat"),
        ("cline", "messages"),
    ] {
        assert!(
            service
                .create_preset_connection(
                    &actor,
                    &version,
                    ConfigRevision::initial(),
                    &input(preset, endpoint)
                )
                .is_err()
        );
    }
    let mut invalid = input("deepseek", "chat");
    invalid.api_key = b"invalid key";
    assert!(
        service
            .create_preset_connection(&actor, &version, ConfigRevision::initial(), &invalid)
            .is_err()
    );
    assert_eq!(service.configuration(&version)?.version.revision, 0);
    assert!(service.resource_audit_events()?.is_empty());
    let created = service.create_preset_connection(
        &actor,
        &version,
        ConfigRevision::initial(),
        &input("deepseek", "chat"),
    )?;
    assert!(matches!(
        service.create_preset_connection(
            &actor,
            &version,
            created.revision(),
            &input("deepseek", "chat")
        ),
        Err(ManagementResourceError::ChannelPresetConflict)
    ));
    assert!(matches!(
        service.create_preset_connection(
            &actor,
            &version,
            ConfigRevision::initial(),
            &input("deepseek", "chat")
        ),
        Err(ManagementResourceError::Store(
            StoreError::ConfigVersionRevisionConflict
        ))
    ));
    let graph = service.configuration(&version)?;
    assert_eq!(graph.version.revision, 1);
    assert_eq!(graph.upstreams.len(), 1);
    assert_eq!(service.resource_audit_events()?.len(), 1);
    service.repository_mut().activate_version(&version)?;
    let mut other = input("cline", "chat");
    other.id = "second";
    assert!(matches!(
        service.create_preset_connection(&actor, &version, created.revision(), &other),
        Err(ManagementResourceError::Store(
            StoreError::ControlPlaneMutationRequiresDraft
        ))
    ));
    Ok(())
}

#[test]
fn preset_connections_can_grant_existing_groups_without_reissuing_keys() -> TestResult {
    let (mut service, version, actor) = test_service()?;
    let first = service.create_preset_connection(
        &actor,
        &version,
        ConfigRevision::initial(),
        &input("deepseek", "chat"),
    )?;
    let mut second = input("kimi-coding-key", "messages");
    second.id = "kimi";
    second.name = "Kimi API Key";
    second.public_model_name = "kimi";
    second.access_group_id = Some(&first.value().access_group_id);
    let result = service.create_preset_connection(&actor, &version, first.revision(), &second)?;
    let graph = service.configuration(&version)?;
    assert_eq!(graph.version.revision, 2);
    assert_eq!(graph.access_groups.len(), 1);
    assert_eq!(graph.access_group_routes.len(), 2);
    assert_eq!(
        result.value().access_group_id,
        first.value().access_group_id
    );
    assert!(graph.credentials.iter().all(|c| c.kind == "bearer"));
    assert_eq!(
        graph
            .endpoints
            .iter()
            .find(|e| e.id.as_str() == result.value().endpoint_id)
            .ok_or("missing endpoint")?
            .base_url,
        "https://api.kimi.com/coding"
    );
    Ok(())
}
