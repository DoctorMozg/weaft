import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const targets = [
  ["x86_64-unknown-linux-musl", "linux", "x64"],
  ["aarch64-unknown-linux-musl", "linux", "arm64"],
  ["x86_64-apple-darwin", "darwin", "x64"],
  ["aarch64-apple-darwin", "darwin", "arm64"],
  ["x86_64-pc-windows-msvc", "win32", "x64"],
  ["aarch64-pc-windows-msvc", "win32", "arm64"],
];

test("packs both released binaries, platform selectors, license, and readme", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "weaft-npm-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const tag = "v2.1.0-rc.1";
  const script = (name) => `#!/bin/sh\nprintf '${name} 2.1.0-rc.1\\n'\n`;
  writeFileSync(join(dir, "weaft"), script("weaft"), { mode: 0o755 });
  writeFileSync(join(dir, "weaft-lint"), script("weaft-lint"), { mode: 0o755 });
  writeFileSync(join(dir, "weaft.exe"), "windows weaft");
  writeFileSync(join(dir, "weaft-lint.exe"), "windows lint");

  for (const [target, os] of targets) {
    if (os === "win32") {
      execFileSync("zip", ["-q", `weaft-${tag}-${target}.zip`, "weaft.exe", "weaft-lint.exe"], {
        cwd: dir,
      });
    } else {
      execFileSync("tar", ["-czf", `weaft-${tag}-${target}.tar.gz`, "weaft", "weaft-lint"], {
        cwd: dir,
      });
    }
  }

  const packer = fileURLToPath(new URL("./package-binaries.mjs", import.meta.url));
  const packages = join(dir, "packages");
  execFileSync(process.execPath, [packer, tag, dir, packages]);

  for (const [, os, cpu] of targets) {
    const windows = os === "win32";
    const archive = join(packages, `doctormozg-weaft-${os}-${cpu}-${tag.slice(1)}.tgz`);
    const readEntry = (entry) =>
      execFileSync("tar", ["-xOzf", archive, `package/${entry}`], { encoding: "utf8" });
    const manifest = JSON.parse(readEntry("package.json"));
    assert.equal(manifest.name, `@doctormozg/weaft-${os}-${cpu}`);
    assert.equal(manifest.version, tag.slice(1));
    assert.deepEqual(manifest.os, [os]);
    assert.deepEqual(manifest.cpu, [cpu]);
    assert.equal(manifest.libc, undefined);
    assert.match(readEntry("LICENSE"), /GNU AFFERO GENERAL PUBLIC LICENSE/);
    assert.match(readEntry("README.md"), new RegExp(`# @doctormozg/weaft-${os}-${cpu}\\n`));
    assert.match(readEntry("README.md"), /npm install -g @doctormozg\/weaft/);
    assert.equal(readEntry(windows ? "weaft.exe" : "weaft"), windows ? "windows weaft" : script("weaft"));
    assert.equal(
      readEntry(windows ? "weaft-lint.exe" : "weaft-lint"),
      windows ? "windows lint" : script("weaft-lint"),
    );
  }

  const archive = join(packages, `doctormozg-weaft-linux-x64-${tag.slice(1)}.tgz`);
  execFileSync("tar", ["-xzf", archive, "-C", dir, "package/weaft", "package/weaft-lint"]);
  assert.equal(
    execFileSync(join(dir, "package", "weaft-lint"), { encoding: "utf8" }),
    "weaft-lint 2.1.0-rc.1\n",
  );
});
