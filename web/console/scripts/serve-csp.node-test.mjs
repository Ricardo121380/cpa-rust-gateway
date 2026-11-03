import assert from "node:assert/strict";
import { createServer, request } from "node:http";
import { once } from "node:events";
import { mkdtemp, mkdir, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { startConsole } from "./serve-csp.mjs";

test("built console preserves authenticated management calls and rejects other origins and paths", async (t) => {
  const directory = await mkdtemp(join(tmpdir(), "cpar-console-"));
  t.after(() => rm(directory, { recursive: true, force: true }));
  await mkdir(join(directory, "assets"));
  for (const file of ["index.html", "assets/main.js", "assets/vendor.js", "assets/index.css"]) {
    await writeFile(join(directory, file), file);
  }
  await writeFile(join(directory, "not-public.txt"), "private");
  const received = [];
  const gateway = createServer(async (req, res) => {
    let body = "";
    for await (const part of req) body += part;
    received.push({ url: req.url, headers: req.headers, body });
    res.writeHead(409, { "Content-Type": "application/json", ETag: '"rev-7"' });
    res.end(JSON.stringify({ error: { code: "management_lifecycle_conflict" } }));
  });
  gateway.listen(0, "127.0.0.1");
  await once(gateway, "listening");
  t.after(() => { gateway.closeAllConnections(); gateway.close(); });
  const target = `http://127.0.0.1:${gateway.address().port}`;
  const server = await startConsole({ directory, port: 0, gateway: target });
  t.after(() => { server.closeAllConnections(); server.close(); });
  const origin = `http://127.0.0.1:${server.address().port}`;

  const asset = await fetch(`${origin}/admin-ui/`);
  assert.equal(await asset.text(), "index.html");
  assert.match(asset.headers.get("Content-Security-Policy"), /script-src 'self'/);
  assert.equal(asset.headers.get("Cache-Control"), "no-store");
  for (const path of ["/not-public.txt", "/admin-ui/not-public.txt", "/v1/responses"]) {
    assert.equal((await fetch(origin + path)).status, 404);
  }
  for (const headers of [{ Origin: "https://other.example" }, { Origin: "null" }, { "Sec-Fetch-Site": "cross-site" }]) {
    assert.equal((await fetch(`${origin}/admin/config-versions`, { headers })).status, 403);
  }
  const wrongHost = await new Promise((resolve, reject) => {
    const call = request(origin + "/admin/config-versions", { headers: { Host: "other.example" } }, (res) => {
      res.resume();
      res.once("end", () => resolve(res.statusCode));
    });
    call.on("error", reject);
    call.end();
  });
  assert.equal(wrongHost, 403);
  assert.equal(received.length, 0);

  const response = await fetch(`${origin}/admin/config-versions?limit=10`, {
    method: "POST",
    headers: {
      Origin: origin, "Content-Type": "application/json", "X-Management-Key": "synthetic-key",
      "X-Management-CSRF-Token": "synthetic-csrf", "X-Config-Version": "draft-1", "If-Match": '"rev-6"',
    },
    body: JSON.stringify({ id: "draft-2" }),
  });
  assert.equal(response.status, 409);
  assert.equal(response.headers.get("ETag"), '"rev-7"');
  assert.equal((await response.json()).error.code, "management_lifecycle_conflict");
  assert.equal(received.length, 1);
  assert.equal(received[0].url, "/admin/config-versions?limit=10");
  assert.equal(received[0].headers.origin, target);
  assert.equal(received[0].headers["x-management-key"], "synthetic-key");
  assert.equal(received[0].headers["x-management-csrf-token"], "synthetic-csrf");
  assert.equal(received[0].headers["x-config-version"], "draft-1");
  assert.equal(received[0].headers["if-match"], '"rev-6"');
  assert.equal(received[0].body, JSON.stringify({ id: "draft-2" }));

  gateway.closeAllConnections();
  await new Promise((resolve) => gateway.close(resolve));
  assert.equal((await fetch(`${origin}/admin/config-versions`)).status, 502);
});

test("management target is a fixed loopback origin", async () => {
  for (const gateway of ["https://example.com", "http://example.com", "http://user:pass@127.0.0.1:18181", "http://127.0.0.1:18181/elsewhere"]) {
    await assert.rejects(startConsole({ directory: ".", gateway }), /HTTP loopback origin/);
  }
});
