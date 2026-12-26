//! Durable Usage-to-billing materialization for P13-05B.
//!
//! The materializer consumes only gateway-owned, secret-free lifecycle events.  It resolves the
//! complete Request/Attempt/Usage lineage before writing a ledger row, and advances its
//! checkpoint only after every row has a ledger decision or durable retry evidence. Provider calls, request
//! bodies, credentials and endpoint URLs are outside this module by construction.

use std::{collections::BTreeMap, error::Error, fmt};

use gateway_core::{AttemptEvent, AttemptOutcome, GatewayEvent, RequestEvent, UsageEvent};
use gateway_store::{
    StoreError,
    billing_ledger::{
        BillingCostConfidence, BillingLedgerEntryInput, BillingPriceCatalog, BillingRecordResult,
        SqliteBillingLedger,
    },
    event_store::{MaterializationEvent, SqliteEventStore, StoredGatewayEvent},
};

use crate::billing_service::{BillingPricingError, find_effective_price_catalog, quote_usage};

/// Stable materializer identity used by the default billing projector.
pub const BILLING_MATERIALIZER_ID: &str = "gateway-usage-to-billing-v1";
/// Maximum event rows admitted to one materializer invocation.
pub const MAX_BILLING_MATERIALIZER_EVENTS: usize = 1_024;
/// Maximum immutable catalogs loaded for one materializer invocation.
pub const MAX_BILLING_CATALOGS: usize = 256;

/// Safe outcome of one bounded billing materializer invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BillingMaterializationReceipt {
    /// Number of event rows scanned after the previous checkpoint.
    pub scanned_events: usize,
    /// Previously failed rows retried in this invocation.
    pub retried_events: usize,
    /// Rows durably retained for later repair after failing this invocation.
    pub failed_events: usize,
    /// Number of new ledger rows inserted.
    pub inserted_rows: usize,
    /// Number of source events replayed idempotently.
    pub replayed_rows: usize,
    /// New high-water event ordinal, if the source returned any rows.
    pub checkpoint_ordinal: Option<i64>,
}

/// Failure at the bounded materialization boundary.
#[derive(Debug)]
pub enum BillingMaterializationError {
    /// The durable source or ledger rejected the operation.
    Store(StoreError),
    /// A complete Request/Attempt/Usage lineage was not available.
    InvalidLineage,
    /// A safe timestamp or retention window could not be represented.
    InvalidTimestamp,
    /// Fixed-point pricing overflowed.
    PricingOverflow,
    /// The source batch exceeded the frozen finite bound.
    BatchTooLarge,
}

impl fmt::Display for BillingMaterializationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(_) => formatter.write_str("billing materializer store unavailable"),
            Self::InvalidLineage => formatter.write_str("billing event lineage is incomplete"),
            Self::InvalidTimestamp => formatter.write_str("billing event timestamp is invalid"),
            Self::PricingOverflow => formatter.write_str("billing quote overflowed"),
            Self::BatchTooLarge => formatter.write_str("billing materializer batch is too large"),
        }
    }
}

impl Error for BillingMaterializationError {}

impl From<StoreError> for BillingMaterializationError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<BillingPricingError> for BillingMaterializationError {
    fn from(_: BillingPricingError) -> Self {
        Self::PricingOverflow
    }
}

/// Materializes a bounded batch after the checkpoint and retries bounded overdue failures.
///
/// Request and Attempt rows are reloaded by request id for every new Usage row.  This makes the
/// checkpoint safe even when the Request/Attempt happened in a prior event batch.  The ledger's
/// source-event uniqueness makes retries safe if a process exits after a ledger insert but before
/// the checkpoint write.
///
/// # Errors
///
/// Returns [`BillingMaterializationError`] when the bounded source, lineage, pricing arithmetic,
/// ledger write, or checkpoint write fails.
pub fn materialize_billing_events(
    event_store: &SqliteEventStore,
    billing_store: &mut SqliteBillingLedger,
    materializer_id: &str,
    max_events: usize,
    retention_ms: u64,
    now_ms: u64,
) -> Result<BillingMaterializationReceipt, BillingMaterializationError> {
    materialize_billing_events_with_retention(
        event_store,
        billing_store,
        materializer_id,
        max_events,
        Some(retention_ms),
        now_ms,
    )
}

/// Materializes with an explicit retention policy; `None` retains entries without automatic expiry.
///
/// Retained rows use the maximum representable storage deadline. No deletion is performed here.
///
/// # Errors
/// Returns the same bounded source, pricing and storage errors as `materialize_billing_events`.
pub fn materialize_billing_events_with_retention(
    event_store: &SqliteEventStore,
    billing_store: &mut SqliteBillingLedger,
    materializer_id: &str,
    max_events: usize,
    retention_ms: Option<u64>,
    now_ms: u64,
) -> Result<BillingMaterializationReceipt, BillingMaterializationError> {
    if max_events == 0 || max_events > MAX_BILLING_MATERIALIZER_EVENTS {
        return Err(BillingMaterializationError::BatchTooLarge);
    }
    let checkpoint = billing_store
        .load_checkpoint(materializer_id)?
        .map_or(0, |value| value.event_ordinal);
    let events = event_store.materialization_events_after(checkpoint, max_events)?;
    let catalogs = billing_store.list_catalogs_bounded(MAX_BILLING_CATALOGS + 1)?;
    if catalogs.len() > MAX_BILLING_CATALOGS {
        return Err(BillingMaterializationError::BatchTooLarge);
    }

    let retries = if now_ms >= 30_000 {
        billing_store.list_materialization_failures_due(
            materializer_id,
            now_ms - 30_000,
            max_events,
        )?
    } else {
        Vec::new()
    };
    let mut receipt = BillingMaterializationReceipt {
        scanned_events: events.len(),
        retried_events: retries.len(),
        failed_events: 0,
        inserted_rows: 0,
        replayed_rows: 0,
        checkpoint_ordinal: events.last().map(|event| event.ordinal),
    };
    for retry in retries {
        let row = event_store
            .materialization_event(retry.event_ordinal)?
            .unwrap_or(MaterializationEvent {
                ordinal: retry.event_ordinal,
                event: None,
            });
        materialize_row(
            event_store,
            billing_store,
            materializer_id,
            &row,
            &catalogs,
            retention_ms,
            now_ms,
            &mut receipt,
        )?;
    }
    for row in &events {
        materialize_row(
            event_store,
            billing_store,
            materializer_id,
            row,
            &catalogs,
            retention_ms,
            now_ms,
            &mut receipt,
        )?;
    }
    if let Some(ordinal) = receipt.checkpoint_ordinal {
        billing_store.save_checkpoint(materializer_id, ordinal, now_ms)?;
    }
    Ok(receipt)
}

#[allow(clippy::too_many_arguments)] // Explicit stores, batch pricing inputs and one receipt; no hidden runtime state.
fn materialize_row(
    event_store: &SqliteEventStore,
    billing_store: &mut SqliteBillingLedger,
    materializer_id: &str,
    row: &MaterializationEvent,
    catalogs: &[BillingPriceCatalog],
    retention_ms: Option<u64>,
    now_ms: u64,
    receipt: &mut BillingMaterializationReceipt,
) -> Result<(), BillingMaterializationError> {
    let result = (|| {
        let Some(stored) = &row.event else {
            return Err(BillingMaterializationError::Store(
                StoreError::InvalidPersistedGatewayEvent,
            ));
        };
        let GatewayEvent::Usage(usage) = stored.event() else {
            return Ok(None);
        };
        let lineage = event_store.events_for_request(usage.request_id())?;
        let input = compile_usage_entry(stored, usage, &lineage, catalogs, retention_ms, now_ms)?;
        Ok(Some(billing_store.record(&input)?))
    })();
    let reason = match result {
        Ok(record) => {
            match record {
                Some(BillingRecordResult::Inserted(_)) => receipt.inserted_rows += 1,
                Some(BillingRecordResult::Replay(_)) => receipt.replayed_rows += 1,
                None => {}
            }
            billing_store.resolve_materialization_failure(materializer_id, row.ordinal, now_ms)?;
            return Ok(());
        }
        Err(BillingMaterializationError::InvalidLineage) => "invalid_lineage",
        Err(BillingMaterializationError::InvalidTimestamp) => "invalid_timestamp",
        Err(
            BillingMaterializationError::PricingOverflow
            | BillingMaterializationError::Store(StoreError::BillingAmountOutOfRange),
        ) => "pricing_overflow",
        Err(BillingMaterializationError::Store(StoreError::InvalidPersistedGatewayEvent)) => {
            "invalid_event"
        }
        Err(error) => return Err(error),
    };
    billing_store.record_materialization_failure(materializer_id, row.ordinal, reason, now_ms)?;
    receipt.failed_events += 1;
    Ok(())
}

pub(crate) fn resolve_usage_lineage(
    usage: &UsageEvent,
    lineage: &[StoredGatewayEvent],
) -> Result<(RequestEvent, AttemptEvent), BillingMaterializationError> {
    let mut request: Option<RequestEvent> = None;
    let mut attempts = BTreeMap::<u64, AttemptEvent>::new();
    let mut matching_usage = false;
    for event in lineage {
        match event.event() {
            GatewayEvent::Request(value) => {
                if let Some(existing) = &request {
                    if existing != value {
                        return Err(BillingMaterializationError::InvalidLineage);
                    }
                } else {
                    request = Some(value.clone());
                }
            }
            GatewayEvent::Attempt(value) => {
                if value.attempt_number() == 0 || value.ended_at_ms() < 0 {
                    return Err(BillingMaterializationError::InvalidLineage);
                }
                if let Some(existing) = attempts.get(&value.attempt_number()) {
                    if existing != value {
                        return Err(BillingMaterializationError::InvalidLineage);
                    }
                } else {
                    attempts.insert(value.attempt_number(), value.clone());
                }
            }
            GatewayEvent::Usage(value) if value == usage => matching_usage = true,
            // Different explicit Attempts are separate observations. Unknown or conflicting
            // ownership cannot be resolved by choosing the latest successful Attempt.
            GatewayEvent::Usage(other)
                if usage.attempt_id().is_none()
                    || other.attempt_id().is_none()
                    || usage.attempt_id() == other.attempt_id() =>
            {
                return Err(BillingMaterializationError::InvalidLineage);
            }
            GatewayEvent::Usage(_)
            | GatewayEvent::RequestFinished(_)
            | GatewayEvent::Health(_)
            | GatewayEvent::Diagnostic(_) => {}
        }
    }
    if !matching_usage {
        return Err(BillingMaterializationError::InvalidLineage);
    }
    let request = request.ok_or(BillingMaterializationError::InvalidLineage)?;
    let attempt = match usage.attempt_id() {
        Some(id) => attempts
            .into_values()
            .find(|attempt| attempt.attempt_id() == id),
        None => attempts.into_iter().next_back().map(|(_, value)| value),
    }
    .ok_or(BillingMaterializationError::InvalidLineage)?;
    if (!matches!(attempt.outcome(), AttemptOutcome::Succeeded) && usage.attempt_id().is_none())
        || attempt.request_id() != request.request_id()
        || usage.request_id() != request.request_id()
    {
        return Err(BillingMaterializationError::InvalidLineage);
    }
    Ok((request, attempt))
}

fn compile_usage_entry(
    stored: &StoredGatewayEvent,
    usage: &UsageEvent,
    lineage: &[StoredGatewayEvent],
    catalogs: &[BillingPriceCatalog],
    retention_ms: Option<u64>,
    now_ms: u64,
) -> Result<BillingLedgerEntryInput, BillingMaterializationError> {
    let (request, attempt) = resolve_usage_lineage(usage, lineage)?;
    let occurred_at_ms = u64::try_from(attempt.ended_at_ms())
        .map_err(|_| BillingMaterializationError::InvalidTimestamp)?;
    let retention_expires_at_ms = match retention_ms {
        Some(retention_ms) => occurred_at_ms
            .checked_add(retention_ms)
            .filter(|deadline| i64::try_from(*deadline).is_ok())
            .ok_or(BillingMaterializationError::InvalidTimestamp)?,
        None => i64::MAX as u64,
    };
    let catalog = find_effective_price_catalog(
        catalogs,
        attempt.upstream_id().as_str(),
        attempt.endpoint_id().as_str(),
        request.public_model(),
        occurred_at_ms,
    );
    let (catalog_version_id, cost_microunits, cost_confidence) = match catalog {
        Some(catalog) => {
            let quote = quote_usage(
                catalog,
                attempt.upstream_id().as_str(),
                attempt.endpoint_id().as_str(),
                request.public_model(),
                usage.usage(),
            )?;
            (
                Some(quote.catalog_version_id),
                quote.cost_microunits,
                quote.confidence,
            )
        }
        None => (None, None, BillingCostConfidence::Unpriced),
    };
    Ok(BillingLedgerEntryInput {
        source_event_id: stored.event_id().to_owned(),
        request_id: request.request_id().as_str().to_owned(),
        response_id: usage.response_id().as_str().to_owned(),
        provider_id: attempt.upstream_id().as_str().to_owned(),
        channel_id: attempt.endpoint_id().as_str().to_owned(),
        account_id: attempt.credential_id().as_str().to_owned(),
        model: request.public_model().to_owned(),
        occurred_at_ms,
        catalog_version_id,
        usage: usage.usage().clone(),
        cost_microunits,
        cost_confidence,
        retention_expires_at_ms,
        recorded_at_ms: now_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_core::{
        AccessGroupId, AttemptEvent, ClientKeyId, CredentialId, EndpointId, GatewayProtocol,
        RequestId, ResponseId, RouteCandidateId, RouteId, UpstreamId, Usage, UsageEvent,
    };

    fn events() -> Result<(SqliteEventStore, RequestId), Box<dyn Error>> {
        events_for("request-1", "response-1")
    }

    fn events_for(
        request_name: &str,
        response_name: &str,
    ) -> Result<(SqliteEventStore, RequestId), Box<dyn Error>> {
        let mut store = SqliteEventStore::open_in_memory()?;
        let request_id = RequestId::try_new(request_name)?;
        let request = gateway_core::RequestEvent::new(
            request_id.clone(),
            ClientKeyId::try_new("client-1")?,
            Some(AccessGroupId::try_new("group-1")?),
            GatewayProtocol::OpenAiResponses,
            "model-a".into(),
            "model-a".into(),
            None,
            false,
        );
        let attempt = AttemptEvent::new(
            request_id.clone(),
            1,
            RouteId::try_new("route-1")?,
            RouteCandidateId::try_new("candidate-1")?,
            CredentialId::try_new("account-1")?,
            EndpointId::try_new("channel-1")?,
            UpstreamId::try_new("provider-1")?,
            "upstream-model".into(),
            900,
            1_000,
            AttemptOutcome::Succeeded,
            gateway_core::AttemptRetryDecision::Completed,
        );
        let usage = UsageEvent::from_usage(
            request_id.clone(),
            ResponseId::try_new(response_name)?,
            &Usage {
                input_tokens: Some(1_000_000),
                output_tokens: Some(500_000),
                ..Usage::default()
            },
        );
        store.append_batch(&[
            GatewayEvent::Request(request),
            GatewayEvent::Attempt(attempt),
            GatewayEvent::Usage(usage),
        ])?;
        Ok((store, request_id))
    }

    fn catalog() -> BillingPriceCatalog {
        BillingPriceCatalog {
            catalog_version_id: "catalog-1".into(),
            effective_at_ms: 100,
            source: gateway_store::billing_ledger::BillingCatalogSource::Test,
            created_at_ms: 100,
            entries: vec![gateway_store::billing_ledger::BillingPriceEntry {
                provider_id: "provider-1".into(),
                channel_id: "channel-1".into(),
                model: "model-a".into(),
                input_microunits_per_million: 2_000_000,
                output_microunits_per_million: 4_000_000,
                reasoning_microunits_per_million: 0,
                cache_read_microunits_per_million: 0,
                cache_creation_microunits_per_million: 0,
                cached_microunits_per_million: 0,
            }],
        }
    }

    #[test]
    fn retention_deadline_must_fit_the_ledger_clock() -> Result<(), Box<dyn Error>> {
        let (events, _) = events()?;
        let mut ledger = SqliteBillingLedger::open_in_memory()?;
        let receipt = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            i64::MAX as u64,
            2_000,
        )?;
        assert_eq!(receipt.failed_events, 1);
        let failures =
            ledger.list_materialization_failures_due(BILLING_MATERIALIZER_ID, 2_000, 16)?;
        assert_eq!(failures[0].reason, "invalid_timestamp");
        Ok(())
    }

    #[test]
    fn oversized_usage_does_not_block_the_next_request() -> Result<(), Box<dyn Error>> {
        let (source, request) = events()?;
        let original = source.list_events()?;
        let mut events = SqliteEventStore::open_in_memory()?;
        events.append_batch(&[
            original[0].event().clone(),
            original[1].event().clone(),
            GatewayEvent::Usage(UsageEvent::from_usage(
                request,
                ResponseId::try_new("oversized")?,
                &Usage {
                    input_tokens: Some(u64::MAX),
                    ..Usage::default()
                },
            )),
        ])?;
        let (next, _) = events_for("next-request", "next-response")?;
        for row in next.list_events()? {
            events.append_batch(&[row.event().clone()])?;
        }
        let mut ledger = SqliteBillingLedger::open_in_memory()?;
        let receipt = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            2000,
        )?;
        assert_eq!(receipt.failed_events, 1);
        assert_eq!(receipt.inserted_rows, 1);
        assert_eq!(ledger.list_bounded(10)?[0].request_id, "next-request");
        let failures =
            ledger.list_materialization_failures_due(BILLING_MATERIALIZER_ID, 2000, 16)?;
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].reason, "pricing_overflow");
        assert_eq!(
            ledger
                .load_checkpoint(BILLING_MATERIALIZER_ID)?
                .ok_or("missing checkpoint")?
                .event_ordinal,
            6
        );
        Ok(())
    }

    #[test]
    fn explicit_usage_attempt_does_not_follow_a_later_attempt() -> Result<(), Box<dyn Error>> {
        let (source, request_id) = events()?;
        let original = source.list_events()?;
        let GatewayEvent::Attempt(first) = original[1].event() else {
            return Err("missing first attempt".into());
        };
        let GatewayEvent::Usage(usage) = original[2].event() else {
            return Err("missing usage".into());
        };
        let later = AttemptEvent::new(
            request_id,
            2,
            RouteId::try_new("route-2")?,
            RouteCandidateId::try_new("candidate-2")?,
            CredentialId::try_new("account-2")?,
            EndpointId::try_new("channel-2")?,
            UpstreamId::try_new("provider-2")?,
            "different-model".into(),
            1100,
            1200,
            AttemptOutcome::Succeeded,
            gateway_core::AttemptRetryDecision::Completed,
        );
        let mut store = SqliteEventStore::open_in_memory()?;
        store.append_batch(&[
            original[0].event().clone(),
            GatewayEvent::Attempt(first.clone()),
            GatewayEvent::Attempt(later),
            GatewayEvent::Usage(usage.clone().with_attempt_id(first.attempt_id().clone())),
        ])?;
        let mut ledger = SqliteBillingLedger::open_in_memory()?;
        let receipt = materialize_billing_events(
            &store,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            2000,
        )?;
        assert_eq!(receipt.inserted_rows, 1);
        let row = ledger.list_bounded(1)?.pop().ok_or("missing ledger row")?;
        assert_eq!(row.account_id, "account-1");
        assert_eq!(row.channel_id, "channel-1");
        assert_eq!(row.occurred_at_ms, 1000);
        Ok(())
    }

    #[test]
    fn conflicting_legacy_usage_cannot_be_assigned_to_one_successful_attempt()
    -> Result<(), Box<dyn Error>> {
        let (source, request_id) = events()?;
        let mut lineage = source.list_events()?;
        let stored = lineage.last().ok_or("missing usage")?.clone();
        let GatewayEvent::Usage(usage) = stored.event() else {
            return Err("expected usage".into());
        };
        // Separate response IDs carrying the same token counts are still ambiguous.
        let (other, _) = events_for(request_id.as_str(), "other-response")?;
        lineage.push(other.list_events()?.pop().ok_or("missing second usage")?);
        assert!(matches!(
            compile_usage_entry(&stored, usage, &lineage, &[], None, 2_000),
            Err(BillingMaterializationError::InvalidLineage)
        ));
        Ok(())
    }

    #[test]
    fn materialization_is_checkpointed_and_idempotent() -> Result<(), Box<dyn Error>> {
        let (events, _request_id) = events()?;
        let mut ledger = SqliteBillingLedger::open_in_memory()?;
        ledger.insert_catalog(&catalog())?;
        let first = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            10_000,
            2_000,
        )?;
        assert_eq!(first.inserted_rows, 1);
        assert_eq!(ledger.list_bounded(10)?.len(), 1);
        let second = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            10_000,
            3_000,
        )?;
        assert_eq!(second.scanned_events, 0);
        assert_eq!(second.inserted_rows, 0);
        assert_eq!(ledger.list_bounded(10)?.len(), 1);
        Ok(())
    }

    #[test]
    fn conflicting_legacy_events_are_quarantined_without_retries_or_ledger_writes()
    -> Result<(), Box<dyn Error>> {
        let (source, _) = events()?;
        let original = source
            .list_events()?
            .into_iter()
            .map(|row| row.event().clone())
            .collect::<Vec<_>>();
        let (other, _) = events_for("request-1", "other-response")?;
        let other = other.list_events()?.pop().ok_or("missing second usage")?;
        let database = std::env::temp_dir().join(format!(
            "cpar-quarantine-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let mut events = SqliteEventStore::open(&database)?;
        events.append_batch(&original)?;
        let connection = gateway_store::open(&database)?;
        connection.execute("INSERT INTO gateway_event_log(event_type,event_id,request_id,payload_json) VALUES ('usage','other-response','request-1',?1)", [serde_json::to_string(other.event())?])?;
        drop(connection);
        let before = events.list_events()?;
        let mut ledger = SqliteBillingLedger::open(&database)?;
        let first = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            2_000,
        )?;
        assert_eq!(first.failed_events, 2);
        assert_eq!(first.inserted_rows, 0);
        let progress = ledger.materialization_progress(BILLING_MATERIALIZER_ID)?;
        assert_eq!(progress.unresolved_failures, 2);
        assert_eq!(progress.quarantined_failures, 2);
        let retry = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            64_000,
        )?;
        assert_eq!(retry.retried_events, 0);
        assert_eq!(retry.failed_events, 0);
        assert!(ledger.list_bounded(10)?.is_empty());
        assert_eq!(events.list_events()?, before);
        let partial = crate::management_operations_service::OperationalUsageQuery {
            allow_partial: true,
            ..Default::default()
        };
        let read =
            crate::management_operations_service::read_operational_usage_page(&events, &partial)?;
        assert_eq!(read.excluded_usage_events, 2);
        assert_eq!(read.excluded_request_groups, 1);
        assert!(read.items.is_empty());
        assert_eq!(
            crate::management_operations_service::compile_operational_usage_page(
                &before, &partial
            )?,
            read
        );
        drop(ledger);
        drop(events);
        std::fs::remove_file(database)?;
        Ok(())
    }

    #[test]
    fn legacy_usage_retry_preserves_source_identity_and_existing_ledger()
    -> Result<(), Box<dyn Error>> {
        let (source, _) = events()?;
        let original = source
            .list_events()?
            .into_iter()
            .map(|event| event.event().clone())
            .collect::<Vec<_>>();
        let database = std::env::temp_dir().join(format!(
            "cpar-legacy-billing-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let mut events = SqliteEventStore::open(&database)?;
        events.append_batch(&original[..2])?;
        let connection = gateway_store::open(&database)?;
        connection.execute(
            "INSERT INTO gateway_event_log(event_type,event_id,request_id,payload_json) VALUES ('usage','response-1','request-1',?1)",
            [serde_json::to_string(&original[2])?],
        )?;
        drop(connection);
        let mut ledger = SqliteBillingLedger::open(&database)?;
        let first = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            2_000,
        )?;
        assert_eq!(first.inserted_rows, 1);
        assert_eq!(first.failed_events, 0);
        let rows = ledger.list_bounded(10)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_event_id, "response-1");
        ledger.record_materialization_failure(
            BILLING_MATERIALIZER_ID,
            3,
            "invalid_event",
            2_000,
        )?;
        assert_eq!(events.append_batch(&original)?, 0);
        let retry = materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            34_000,
        )?;
        assert_eq!(retry.retried_events, 1);
        assert_eq!(retry.replayed_rows, 1);
        assert_eq!(retry.inserted_rows, 0);
        assert_eq!(retry.failed_events, 0);
        assert!(
            ledger
                .list_materialization_failures_due(BILLING_MATERIALIZER_ID, 34_000, 10)?
                .is_empty()
        );
        assert_eq!(ledger.list_bounded(10)?.len(), 1);
        drop(ledger);
        drop(events);
        std::fs::remove_file(database)?;
        Ok(())
    }

    #[test]
    fn incomplete_lineage_does_not_block_later_events_and_repairs_after_arrival()
    -> Result<(), Box<dyn Error>> {
        let (late, _) = events_for("request-late", "response-late")?;
        let late = late
            .list_events_after_ordinal_bounded(0, 10)?
            .into_iter()
            .map(|event| event.event().clone())
            .collect::<Vec<_>>();
        let (normal, _) = events()?;
        let normal = normal
            .list_events_after_ordinal_bounded(0, 10)?
            .into_iter()
            .map(|event| event.event().clone())
            .collect::<Vec<_>>();
        let mut source = SqliteEventStore::open_in_memory()?;
        source.append_batch(&late[2..])?;
        source.append_batch(&normal)?;
        let mut ledger = SqliteBillingLedger::open_in_memory()?;
        let first = materialize_billing_events(
            &source,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            1_000,
        )?;
        assert_eq!(first.failed_events, 1);
        assert_eq!(first.inserted_rows, 1);
        assert_eq!(first.checkpoint_ordinal, Some(4));
        assert_eq!(
            ledger
                .list_materialization_failures_due(BILLING_MATERIALIZER_ID, 1_000, 10)?
                .len(),
            1
        );
        let early = materialize_billing_events(
            &source,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            2_000,
        )?;
        assert_eq!(early.retried_events, 0);
        source.append_batch(&late[..2])?;
        let repaired = materialize_billing_events(
            &source,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            32_000,
        )?;
        assert_eq!(repaired.retried_events, 1);
        assert_eq!(repaired.failed_events, 0);
        assert_eq!(repaired.inserted_rows, 1);
        assert_eq!(ledger.list_bounded(10)?.len(), 2);
        assert!(
            ledger
                .list_materialization_failures_due(BILLING_MATERIALIZER_ID, 32_000, 10)?
                .is_empty()
        );
        let replay = materialize_billing_events(
            &source,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            100_000,
            64_000,
        )?;
        assert_eq!(replay.inserted_rows, 0);
        assert_eq!(replay.retried_events, 0);
        Ok(())
    }

    #[test]
    fn missing_catalog_is_explicitly_unpriced() -> Result<(), Box<dyn Error>> {
        let (events, _request_id) = events()?;
        let mut ledger = SqliteBillingLedger::open_in_memory()?;
        materialize_billing_events(
            &events,
            &mut ledger,
            BILLING_MATERIALIZER_ID,
            16,
            10_000,
            2_000,
        )?;
        let row = ledger.list_bounded(1)?.pop().ok_or("ledger row missing")?;
        assert_eq!(row.cost_microunits, None);
        assert_eq!(row.cost_confidence, BillingCostConfidence::Unpriced);
        Ok(())
    }
}
