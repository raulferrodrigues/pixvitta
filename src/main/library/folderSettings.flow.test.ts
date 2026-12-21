import assert from "node:assert/strict";
import { mkdtemp, rm, utimes, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { test, type TestContext } from "node:test";
import { syntheticPng } from "../testing/fakeWeb";
import { createLibraryHarness } from "../testing/libraryHarness";

// A local folder open on its own loads with what it remembers, and tells the
// renderer what that is. In a mix, every folder follows the app settings.

// Each file is modified a day after the one before it, in the order given.
async function folderWith(t: TestContext, names: string[]): Promise<string> {
  const folder = await mkdtemp(path.join(os.tmpdir(), "pixvitta-folder-settings-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  for (const [index, name] of names.entries()) {
    const file = path.join(folder, name);
    await writeFile(file, syntheticPng(8, 8));
    const time = new Date(Date.UTC(2026, 0, 1 + index));
    await utimes(file, time, time);
  }
  return folder;
}

test("a folder open on its own loads with the settings it remembers, and a mix with the app settings", async (t) => {
  const harness = await createLibraryHarness(t);
  const remembering = await folderWith(t, ["a.png", "b.png", "c.png"]);
  const other = await folderWith(t, ["x.png"]);
  harness.rememberFolder(remembering, { fileOrder: "modified", viewerLayout: "immersive", viewMode: "continuous" });

  assert.equal(await harness.open(remembering), true);
  assert.deepEqual(harness.collection.items.map((item) => item.name), ["c.png", "b.png", "a.png"]);
  assert.deepEqual(harness.collection.source.folder, {
    location: remembering,
    settings: { fileOrder: "modified", viewerLayout: "immersive", viewMode: "continuous" }
  });

  harness.rememberFolder(remembering, { reverseFileOrder: true });
  assert.equal(await harness.refresh(), true);
  assert.deepEqual(harness.collection.items.map((item) => item.name), ["a.png", "b.png", "c.png"]);

  harness.rememberFolder(remembering, { fileOrder: "modified", reverseFileOrder: false });
  assert.equal(await harness.refresh(), true);
  assert.deepEqual(harness.collection.items.map((item) => item.name), ["c.png", "b.png", "a.png"]);

  // Adding a source reorders the folder by the app order straight away.
  assert.equal(await harness.add(other), "added");
  assert.deepEqual(harness.collection.items.map((item) => item.name), ["a.png", "x.png", "b.png", "c.png"]);
  assert.equal(harness.collection.source.folder, undefined);

  assert.equal(await harness.open(other), true);
  assert.deepEqual(harness.collection.source.folder, { location: other, settings: {} });
});
