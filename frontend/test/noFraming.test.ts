// The dev server serves index.html itself, so it forbids framing Loft as the backend does (guard::never_framed).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { AddressInfo } from "node:net";
import { createServer } from "vite";

test("the dev server's page can't be framed by another site", async () => {
  const vite = await createServer({ logLevel: "silent", server: { host: "127.0.0.1", port: 0, hmr: false } });
  try {
    await vite.listen();
    const { port } = vite.httpServer!.address() as AddressInfo;
    for (const path of ["/", "/needs-you", "/index.html"]) {
      const r = await fetch(`http://127.0.0.1:${port}${path}`, { headers: { accept: "text/html" } });
      assert.equal(r.status, 200, path);
      assert.match(await r.text(), /<div id="root">/, path);
      assert.equal(r.headers.get("x-frame-options"), "DENY", path);
      assert.equal(r.headers.get("content-security-policy"), "frame-ancestors 'none'", path);
    }
  } finally {
    await vite.close();
  }
});
