import { beforeEach, expect, it, vi } from "vitest";

let data: typeof import("../mock/seed");
let fetchMock: typeof import("../mock/server").mockFetch;
beforeEach(async () => {
  vi.resetModules();
  data = await import("../mock/seed");
  data.versions[0].status = "draft";
  fetchMock = (await import("../mock/server")).mockFetch;
});

function create(enabled: boolean, revision = data.versions[0].revision, b = data.bindings[0]) {
  return fetchMock(new Request(`http://localhost/admin/endpoints/${b.endpoint_id}/credential-bindings`, {
    method: "POST", headers: { "Content-Type": "application/json", "X-Management-Key": "synthetic-binding-test", "X-Config-Version": data.versions[0].id, "If-Match": `"${revision}"` },
    body: JSON.stringify({ credential_id: b.credential_id, enabled, priority: b.priority, weight: b.weight, concurrency: b.concurrency }),
  }));
}

it("rejects duplicate binding creation without changing the binding or revision", async () => {
  const original = { ...data.bindings[0] };
  const revision = data.versions[0].revision;
  const result = await create(!original.enabled);
  expect(result.status).toBe(500);
  expect(await result.json()).toMatchObject({ error: { code: "management_internal_error" } });
  expect(data.bindings[0]).toEqual(original);
  expect(data.versions[0].revision).toBe(revision);
});

it("checks a stale revision before attempting duplicate creation", async () => {
  const result = await create(false, "rev-0");
  expect(result.status).toBe(409);
  expect(await result.json()).toMatchObject({ error: { code: "management_revision_conflict" } });
});

it("still creates a previously absent binding at the supplied initial state", async () => {
  const binding = data.bindings.shift()!;
  const result = await create(false, data.versions[0].revision, binding);
  expect(result.status).toBe(201);
  expect(await result.json()).toEqual({ ...binding, enabled: false });
  expect(data.versions[0].revision).toBe("rev-46");
});
