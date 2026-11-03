// Serve the independent console and proxy its same-origin management requests to a loopback gateway.
// Usage: CONSOLE_GATEWAY=http://127.0.0.1:18181 npm start -- [dir=dist] [port=8790]
import { createServer, request } from "node:http";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const CSP = "default-src 'self'; base-uri 'none'; connect-src 'self'; form-action 'none'; frame-ancestors 'none'; img-src 'self' data:; object-src 'none'; script-src 'self'; style-src 'self'";
const FILES = new Map([
  ["/admin-ui/", ["index.html", "text/html; charset=utf-8"]],
  ["/admin-ui/assets/index.css", ["assets/index.css", "text/css; charset=utf-8"]],
  ["/admin-ui/assets/main.js", ["assets/main.js", "text/javascript; charset=utf-8"]],
  ["/admin-ui/assets/vendor.js", ["assets/vendor.js", "text/javascript; charset=utf-8"]],
]);
const HOP_HEADERS = new Set(["connection", "keep-alive", "proxy-authenticate", "proxy-authorization", "te", "trailer", "transfer-encoding", "upgrade"]);

function end(res, status, body = "") {
  res.writeHead(status, { "Content-Type": "text/plain; charset=utf-8" });
  res.end(body);
}

export async function startConsole({ directory, port = 8790, gateway = "http://127.0.0.1:18181" }) {
  const target = new URL(gateway);
  if (target.protocol !== "http:" || !["127.0.0.1", "[::1]"].includes(target.hostname)
    || target.username || target.password || target.pathname !== "/" || target.search || target.hash) {
    throw new Error("CONSOLE_GATEWAY must be an HTTP loopback origin, such as http://127.0.0.1:18181");
  }
  const assets = new Map(await Promise.all([...FILES].map(async ([route, [file, type]]) =>
    [route, { body: await readFile(resolve(directory, file)), type }])));
  const server = createServer((req, res) => {
    res.setHeader("Content-Security-Policy", CSP);
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("Referrer-Policy", "no-referrer");
    res.setHeader("X-Content-Type-Options", "nosniff");
    res.setHeader("X-Frame-Options", "DENY");
    const localPort = server.address().port;
    const hosts = [`127.0.0.1:${localPort}`, `localhost:${localPort}`];
    if (!hosts.includes(req.headers.host)) return end(res, 403);
    const origin = `http://${req.headers.host}`;
    // Check browser provenance before translating Origin for the gateway's own CSRF checks.
    if ((req.headers.origin && req.headers.origin !== origin) || req.headers["sec-fetch-site"] === "cross-site") {
      return end(res, 403);
    }
    const url = new URL(req.url, origin);
    if (url.origin !== origin) return end(res, 400);
    if (url.pathname === "/admin" || url.pathname.startsWith("/admin/")) {
      const hopHeaders = new Set([...HOP_HEADERS, ...(req.headers.connection || "").toLowerCase().split(",").map((s) => s.trim())]);
      const headers = Object.fromEntries(Object.entries(req.headers).filter(([name]) =>
        !hopHeaders.has(name) && name !== "host" && name !== "forwarded" && !name.startsWith("x-forwarded-")));
      headers.host = target.host;
      headers.origin = target.origin;
      const upstream = request(new URL(url.pathname + url.search, target), { method: req.method, headers }, (response) => {
        res.writeHead(response.statusCode, Object.fromEntries(Object.entries(response.headers).filter(([name]) =>
          !HOP_HEADERS.has(name) && !name.startsWith("access-control-"))));
        response.on("error", () => res.destroy());
        response.pipe(res);
      });
      upstream.on("error", () => {
        if (res.headersSent) res.destroy();
        else end(res, 502, "Management gateway unavailable");
      });
      req.on("error", () => upstream.destroy());
      res.on("close", () => upstream.destroy());
      req.pipe(upstream);
      return;
    }
    if (!["GET", "HEAD"].includes(req.method)) return end(res, 405);
    if (url.pathname === "/" || url.pathname === "/admin-ui") {
      res.writeHead(308, { Location: "/admin-ui/" });
      return res.end();
    }
    const asset = assets.get(url.pathname);
    if (!asset) return end(res, 404);
    res.writeHead(200, { "Content-Type": asset.type });
    res.end(req.method === "HEAD" ? undefined : asset.body);
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", resolve);
  });
  return server;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const directory = resolve(fileURLToPath(new URL("..", import.meta.url)), process.argv[2] || "dist");
  const port = Number(process.argv[3] || 8790);
  await startConsole({ directory, port, gateway: process.env.CONSOLE_GATEWAY });
  console.log(`CPAR console listening at http://127.0.0.1:${port}/admin-ui/`);
}
