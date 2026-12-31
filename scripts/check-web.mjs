// Start the built gallery the way a browser does, up to the point where it needs a page.
// Older wasm-opt versions (108, for one) write a file that builds fine and then fails here.
//   node scripts/check-web.mjs website/gallery/pkg
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const dir = process.argv[2] ?? "website/gallery/pkg";
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "glowkit-web-"));
const js = path.join(tmp, "gallery.mjs");
fs.copyFileSync(path.join(dir, "glowkit-gallery.js"), js);
let code = 0;
try {
  const { initSync } = await import(pathToFileURL(js));
  initSync({ module: fs.readFileSync(path.join(dir, "glowkit-gallery_bg.wasm")) });
  console.log(`${dir} starts`);
} catch (e) {
  console.error(`${dir} does not start: ${e}`);
  code = 1;
}
fs.rmSync(tmp, { recursive: true, force: true });
process.exit(code);
