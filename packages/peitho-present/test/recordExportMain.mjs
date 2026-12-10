import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const packageDir = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const fixture = JSON.parse(readFileSync(join(packageDir, "test/fixtures/export-main-measurements.json"), "utf8"));
const historicalProtocol = JSON.parse(readFileSync(join(packageDir, "test/fixtures/export-main-protocol.json"), "utf8"));
const revision = "80eb2118e61fc8d60184e31d78142997ffce1013";
if (fixture.revision !== revision) throw new Error("Unexpected main measurement revision");
const archiveDir = mkdtempSync(join(packageDir, "test/.export-main-"));
try {
  const source = "packages/peitho-present/src";
  const archive = execFileSync("git", ["archive", revision, source, "bindings"], { cwd: resolve(packageDir, "../..") });
  const extracted = spawnSync("tar", ["-x", "-C", archiveDir], { input: archive });
  if (extracted.status !== 0) throw new Error(extracted.stderr.toString());
  const mainSource = join(archiveDir, source, historicalProtocol.sourceFile);
  if (!existsSync(mainSource)) throw new Error("The archived main measurement source is missing");
  const result = spawnSync("npm", ["test", "--", "test/exportMeasure.test.ts", "-t", "^(matches recorded main measurement:|matches main's zero-height theme failure$)"], {
    cwd: packageDir, stdio: "inherit", env: { ...process.env,
      EXPORT_MAIN_MEASURE_SOURCE: mainSource }
  });
  if (result.error) throw result.error;
  process.exitCode = result.status ?? 1;
} finally {
  rmSync(archiveDir, { recursive: true, force: true });
}
