import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";

const require = createRequire(import.meta.url);
const platforms = new Set([
  "darwin-arm64",
  "darwin-x64",
  "linux-arm64",
  "linux-x64",
  "win32-arm64",
  "win32-x64",
]);

// Each executable comes from its own crate.
const crates = { weaft: "weaft-cli", "weaft-lint": "weaft-lint" };

function executablePath(name) {
  const target = `${process.platform}-${process.arch}`;
  const install = `cargo install ${crates[name]}`;
  if (!platforms.has(target)) {
    throw new Error(`weaft does not ship a binary for ${target}. Build it with: ${install}`);
  }
  const pkg = `@doctormozg/weaft-${target}`;
  try {
    const file = process.platform === "win32" ? `${name}.exe` : name;
    return join(dirname(require.resolve(`${pkg}/package.json`)), file);
  } catch (error) {
    throw new Error(
      `weaft binary package ${pkg} is missing. Reinstall with optional dependencies enabled, or run: ${install}`,
      { cause: error },
    );
  }
}

function fail(error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
}

export function launch(name) {
  try {
    // Keep the child out of the terminal's process group on POSIX, so the
    // wrapper forwards Ctrl+C and the child gets a single interrupt.
    const child = spawn(executablePath(name), process.argv.slice(2), {
      stdio: "inherit",
      detached: process.platform !== "win32",
    });
    const interrupt = () => child.kill("SIGINT");
    const terminate = () => child.kill("SIGTERM");
    process.on("SIGINT", interrupt);
    process.on("SIGTERM", terminate);
    child.on("error", fail);
    child.on("close", (code, signal) => {
      process.off("SIGINT", interrupt);
      process.off("SIGTERM", terminate);
      process.exitCode ??= code ?? (signal === "SIGINT" ? 130 : signal === "SIGTERM" ? 143 : 1);
    });
  } catch (error) {
    fail(error);
  }
}
