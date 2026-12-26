#!/usr/bin/env ruby

require "json"
require "English"

root = File.expand_path("..", __dir__)
metadata_json = IO.popen(["cargo", "metadata", "--format-version", "1", "--no-deps"], chdir: root, &:read)
abort "crate-boundaries: cargo metadata failed" unless $CHILD_STATUS.success?

metadata = JSON.parse(metadata_json)
workspace_ids = metadata.fetch("workspace_members")
packages = metadata.fetch("packages").select { |package| workspace_ids.include?(package.fetch("id")) }
workspace_names = packages.map { |package| package.fetch("name") }.sort

allowed = {
  # The binary is the sole deployment-composition root. P12-05 adds the explicitly bounded
  # data-plane adapter and its immutable RouteSnapshot, encrypted Credential-pool, direct egress,
  # protocol, and JSON dependencies here only; lower-layer rules still prevent them from flowing
  # back into library crates.
  # Live configuration application atomically replaces the complete serving generation in this
  # composition root; arc-swap is already the workspace's reviewed snapshot primitive.
  # M4 native filesystem sampling stays in the composition root through safe rustix fs APIs.
  # ADR-0102 fingerprints the actual process-proxy transport here with the existing sha2
  # workspace primitive; the domain identity contains only the bounded digest.
  # B-02 uses the existing tokio-tungstenite workspace client only in dev-dependencies to
  # exercise the production composition over a real loopback Responses WebSocket.
  "gateway" => %w[actix-web arc-swap futures-util gateway-auth gateway-catalog gateway-control gateway-core gateway-http-actix gateway-observability gateway-protocol gateway-router gateway-store gateway-upstream getrandom libc protocol-anthropic protocol-openai-chat protocol-openai-responses provider-anthropic-compatible provider-gemini provider-grok provider-kiro provider-openai-compatible reqwest rustix serde serde_json sha2 tokio tokio-tungstenite tracing zeroize],
  # Administrator passwords use the reviewed Argon2id primitive here; HTTP and persistence
  # remain in their existing adapter/store layers. No other dependency edge is widened.
  "gateway-auth" => %w[argon2 gateway-core getrandom hmac libc sha2 subtle zeroize],
  "gateway-catalog" => %w[gateway-core gateway-provider gateway-store rusqlite tokio],
  # ADR-0128 serializes the bounded typed Usage projection with the existing serde primitive.
  # It adds no transport, storage or Provider dependency to the control layer.
  "gateway-control" => %w[gateway-auth gateway-catalog gateway-core gateway-observability gateway-protocol gateway-router gateway-store gateway-upstream serde serde_json sha2 zeroize],
  "gateway-core" => %w[serde serde_json],
  # P11-01/P12-08D4's differential gate is a test-only leaf under tests/differential. It may depend
  # on the protocol/router crates whose behavior it projects because nothing depends on it; the
  # direction never reverses.
  "differential-gate" => %w[gateway-core gateway-router gateway-store gateway-upstream protocol-anthropic protocol-openai-chat protocol-openai-responses provider-grok provider-kiro serde serde_json],
  # P13-10A keeps the public Responses WebSocket edge in this Actix adapter. actix-ws is the
  # runtime upgrade/framing primitive; tokio-tungstenite is dev-only for the real loopback client.
  # Authorized channel enrollment reuses the provider credential parsers and native Grok store/
  # Device OAuth flow; time handles provider expiry. Deployment still injects the store and keys.
  "gateway-http-actix" => %w[actix-web actix-ws base64 criterion futures-util gateway-auth gateway-control gateway-core gateway-observability gateway-protocol gateway-router gateway-store gateway-stream gateway-upstream getrandom protocol-anthropic protocol-openai-chat protocol-openai-responses provider-anthropic-compatible provider-gemini provider-grok provider-kiro provider-openai-compatible reqwest serde serde_json sha2 subtle time tokio tokio-tungstenite url zeroize],
  "gateway-observability" => %w[gateway-core opentelemetry serde serde_json sha2 tokio tracing tracing-subscriber],
  "gateway-protocol" => %w[gateway-core],
  "gateway-provider" => %w[criterion gateway-core serde serde_json tokio],
  # ADR-0115 adds the pure Responses tool-set/identity view to production admission. It has no
  # Provider/HTTP/Router dependency. Other concrete protocol/provider edges remain dev-only.
  "gateway-router" => %w[arc-swap gateway-auth gateway-catalog gateway-core gateway-protocol gateway-provider gateway-upstream proptest protocol-anthropic protocol-openai-chat protocol-openai-responses provider-anthropic-compatible provider-openai-compatible serde_json sha2 tokio],
  "gateway-store" => %w[base64 chacha20poly1305 gateway-core gateway-observability getrandom libc rusqlite serde serde_json sha2 tokio zeroize],
  "gateway-stream" => %w[gateway-core gateway-protocol proptest tokio tokio-util],
  # Browser emulation is isolated in the transport leaf. Providers select the bounded profile,
  # while routing and protocol crates remain independent of both HTTP client implementations.
  "gateway-upstream" => %w[arc-swap bytes futures-util gateway-auth gateway-core gateway-provider moka reqwest tokio url wreq wreq-util zeroize],
  "protocol-anthropic" => %w[gateway-core gateway-protocol proptest serde serde_json],
  "protocol-openai-chat" => %w[gateway-core proptest serde serde_json],
  # ADR-0117 reuses the existing pure URL parser for closed hosted sources/citations; no I/O.
  "protocol-openai-responses" => %w[gateway-core gateway-protocol proptest serde serde_json url],
  # ADR-0127 / #68 confines the pinned CPA o200k estimator to this Provider adapter.
  # Core, Router and protocol crates remain independent of the tokenizer implementation.
  "provider-anthropic-compatible" => %w[gateway-core gateway-provider gateway-upstream protocol-anthropic serde serde_json tiktoken-rs zeroize],
  # RUSTSEC-2026-0387: p256 owns its system RNG; the direct rand_core edge is removed.
  "provider-gemini" => %w[gateway-core gateway-upstream serde serde_json sha2 url zeroize],
  "provider-grok" => %w[base64 flate2 gateway-catalog gateway-core gateway-provider gateway-router gateway-store gateway-upstream getrandom hmac p256 protocol-openai-responses rusqlite serde serde_json sha2 time tokio tracing url zeroize],
  "provider-kiro" => %w[gateway-catalog gateway-core gateway-provider gateway-store gateway-stream gateway-upstream protocol-anthropic serde serde_json tokio url zeroize],
  "provider-openai-compatible" => %w[base64 gateway-catalog gateway-core gateway-provider gateway-upstream protocol-openai-chat protocol-openai-responses serde serde_json time tokio zeroize],
}

errors = []
errors << "workspace member set differs from boundary policy" unless workspace_names == allowed.keys.sort

packages.each do |package|
  name = package.fetch("name")
  actual = package.fetch("dependencies").map { |dependency| dependency.fetch("name") }.uniq.sort
  expected = allowed.fetch(name, []).sort
  errors << "#{name}: expected #{expected.inspect}, got #{actual.inspect}" unless actual == expected
end

if errors.empty?
  puts "crate-boundaries: ok (#{packages.length} workspace packages)"
else
  warn errors.join("\n")
  exit 1
end
