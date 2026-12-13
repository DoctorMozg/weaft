import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { before, after, describe, test } from "node:test";
import { fileURLToPath } from "node:url";

const launchSource = fileURLToPath(new URL("../lib/launch.js", import.meta.url));
const skip = process.platform === "win32" && "fake shell executables need POSIX";

// Mirrors an install: launch.js lives in node_modules and finds its sibling platform package.
function stage(root, { withPlatformPackage, name = "weaft" }) {
  const modules = join(root, "node_modules", "@doctormozg");
  mkdirSync(join(modules, "weaft", "lib"), { recursive: true });
  copyFileSync(launchSource, join(modules, "weaft", "lib", "launch.js"));
  writeFileSync(join(modules, "weaft", "package.json"), '{"type":"module"}');
  if (withPlatformPackage) {
    const platform = join(modules, `weaft-${process.platform}-${process.arch}`);
    mkdirSync(platform);
    writeFileSync(join(platform, "package.json"), '{"name":"fake","version":"0.0.0"}');
    writeFileSync(join(platform, "weaft"), '#!/bin/sh\necho "args:$*"\nexit 7\n', { mode: 0o755 });
  }
  const runner = join(root, "run.mjs");
  writeFileSync(
    runner,
    `import { launch } from "./node_modules/@doctormozg/weaft/lib/launch.js";\nlaunch(${JSON.stringify(name)});\n`,
  );
  return runner;
}

describe("launch", { skip }, () => {
  let root;
  before(() => {
    root = mkdtempSync(join(tmpdir(), "weaft-launch-"));
  });
  after(() => rmSync(root, { recursive: true, force: true }));

  test("forwards arguments and propagates the exit code", () => {
    const runner = stage(join(root, "ok"), { withPlatformPackage: true });
    const result = spawnSync(process.execPath, [runner, "build", "--strict"], { encoding: "utf8" });
    assert.equal(result.status, 7);
    assert.equal(result.stdout, "args:build --strict\n");
  });

  test("reports a missing platform package", () => {
    const runner = stage(join(root, "missing"), { withPlatformPackage: false });
    const result = spawnSync(process.execPath, [runner], { encoding: "utf8" });
    assert.equal(result.status, 1);
    assert.match(result.stderr, /weaft-.+ is missing/);
    assert.match(result.stderr, /cargo install weaft-cli/);
  });

  test("names the weaft-lint crate when weaft-lint is missing", () => {
    const runner = stage(join(root, "missing-lint"), { withPlatformPackage: false, name: "weaft-lint" });
    const result = spawnSync(process.execPath, [runner], { encoding: "utf8" });
    assert.equal(result.status, 1);
    assert.match(result.stderr, /cargo install weaft-lint$/m);
  });
});
