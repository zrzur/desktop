// THIRD-PARTY-NOTICES.txt for the desktop app: the licence of every Rust
// crate compiled into it (normal dependencies of src-tauri, for the system
// it is built on; build-only and test-only crates do not ship). The npm
// packages are build tooling only and ship nothing.
//
//   node scripts/rust-notices.mjs [--target <triple>] [--out <file>]
//
// Plain Node, no dependencies: reads `cargo metadata`, which only reads
// Cargo.lock and the crates already downloaded (it downloads missing ones).
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense|copyright)([-._].*)?$/i;

/** The crates that ship: walked from `root` along normal dependencies only */
export function shippedPackages(metadata) {
  const byId = new Map(metadata.packages.map((p) => [p.id, p]));
  const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]));
  const root = metadata.resolve.root;
  const seen = new Set([root]);
  const queue = [root];
  while (queue.length) {
    const node = nodes.get(queue.shift());
    for (const dep of node?.deps ?? []) {
      const normal = dep.dep_kinds.some((k) => k.kind === null);
      if (normal && !seen.has(dep.pkg)) {
        seen.add(dep.pkg);
        queue.push(dep.pkg);
      }
    }
  }
  seen.delete(root);
  return [...seen]
    .map((id) => byId.get(id))
    .filter(Boolean)
    .sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
}

function licenceTexts(pkg) {
  const dir = dirname(pkg.manifest_path);
  const files = existsSync(dir)
    ? readdirSync(dir)
        .filter((f) => LICENSE_FILE.test(f) && statSync(join(dir, f)).isFile())
        .sort()
    : [];
  if (pkg.license_file) {
    const named = join(dir, pkg.license_file);
    if (existsSync(named) && !files.some((f) => join(dir, f) === named)) files.push(pkg.license_file);
  }
  return files.map((f) => ({ file: f, text: readFileSync(join(dir, f), "utf8").trim() }));
}

export function noticesText(packages) {
  const parts = [
    "Zrzur desktop: third-party software",
    "",
    "The Zrzur desktop app is licensed under the GNU Affero General Public",
    "License, version 3 (AGPL-3.0-only). It includes the following crates,",
    "each under its own licence, reproduced below.",
    "",
  ];
  const missing = [];
  // the same text (one Apache or MIT file in many crates of one project)
  // is printed once, under every crate that carries it
  const byText = new Map();
  parts.push("Crates", "");
  for (const pkg of packages) {
    const line = `${pkg.name} ${pkg.version} (${pkg.license ?? "see its licence file"})${pkg.repository ? ` ${pkg.repository}` : ""}`;
    parts.push(line);
    const texts = licenceTexts(pkg);
    if (texts.length === 0) missing.push(`${pkg.name} ${pkg.version}`);
    for (const { text } of texts) {
      const key = text.replace(/\s+/g, " ");
      const entry = byText.get(key) ?? { text, crates: [] };
      entry.crates.push(`${pkg.name} ${pkg.version}`);
      byText.set(key, entry);
    }
  }
  parts.push("");
  if (missing.length) {
    parts.push(
      "These crates ship no licence file; their licence is the expression above:",
      ...missing.map((m) => `  ${m}`),
      "",
    );
  }
  for (const { text, crates } of byText.values()) {
    parts.push("=".repeat(72), `Used by: ${crates.join(", ")}`, "", text, "");
  }
  return { text: parts.join("\n"), missing };
}

function main() {
  const args = process.argv.slice(2);
  const opt = (name) => {
    const i = args.indexOf(name);
    return i === -1 ? undefined : args[i + 1];
  };
  const target = opt("--target");
  const out = opt("--out") ?? join(ROOT, "src-tauri", "gen", "THIRD-PARTY-NOTICES.txt");
  const cargoArgs = ["metadata", "--format-version", "1", "--manifest-path", join(ROOT, "src-tauri", "Cargo.toml"), "--locked"];
  if (target) cargoArgs.push("--filter-platform", target);
  else {
    const host = /host: (\S+)/.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))?.[1];
    if (host) cargoArgs.push("--filter-platform", host);
  }
  const metadata = JSON.parse(execFileSync("cargo", cargoArgs, { encoding: "utf8", maxBuffer: 256 * 1024 * 1024 }));
  const packages = shippedPackages(metadata);
  const { text, missing } = noticesText(packages);
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, text);
  console.log(`${packages.length} crates, ${Math.round(text.length / 1024)} KB -> ${out}`);
  if (missing.length) console.log(`no licence file (expression only): ${missing.join(", ")}`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();
