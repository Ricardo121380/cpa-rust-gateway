//! Exact-pair scheduling edits and unlinking; credentials and history are independently owned.
use super::{
    ConfigRevision, ConfigVersionId, CredentialId, EndpointCredentialBindingConfiguration,
    EndpointId, ManagementActor, ManagementMutationService, ManagementResourceError,
    ResourceAction, Revisioned, compatible_binding_audit_id,
};

impl ManagementMutationService {
    /// Replaces scheduling fields on one owned binding in a conditional draft transaction.
    ///
    /// # Errors
    ///
    /// Rejects missing pairs, changed ownership, stale revisions, non-drafts and failed writes.
    pub fn update_endpoint_credential_binding(
        &mut self,
        actor: &ManagementActor,
        version: &ConfigVersionId,
        revision: ConfigRevision,
        binding: EndpointCredentialBindingConfiguration,
    ) -> Result<Revisioned<EndpointCredentialBindingConfiguration>, ManagementResourceError> {
        let id = compatible_binding_audit_id(&binding.endpoint_id, &binding.credential_id);
        let audit = self.audit(
            "endpoint_credential_binding_updated",
            actor,
            version,
            "endpoint_credential_binding",
            &id,
        )?;
        let ((), next) =
            self.repository
                .mutate_draft_configuration(version, revision.as_i64(), |tx| {
                    tx.update_endpoint_credential_binding(version, &binding)?;
                    tx.record_management_resource_audit_event(&audit, version)
                })?;
        Ok(Revisioned::new(binding, ConfigRevision::try_new(next)?))
    }

    /// Removes only the exact binding and its dependent egress profile.
    ///
    /// # Errors
    ///
    /// Rejects absent pairs, stale revisions, non-drafts and failed writes.
    pub fn delete_endpoint_credential_binding(
        &mut self,
        actor: &ManagementActor,
        version: &ConfigVersionId,
        revision: ConfigRevision,
        endpoint: &EndpointId,
        credential: &CredentialId,
    ) -> Result<ConfigRevision, ManagementResourceError> {
        let id = compatible_binding_audit_id(endpoint, credential);
        self.delete_resource(
            actor,
            version,
            revision,
            ResourceAction {
                action: "endpoint_credential_binding_deleted",
                resource_kind: "endpoint_credential_binding",
                resource_id: &id,
            },
            |tx| tx.delete_endpoint_credential_binding(version, endpoint, credential),
        )
    }
}
