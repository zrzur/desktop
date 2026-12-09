import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { noticesText, shippedPackages } from "../scripts/rust-notices.mjs";

const readText = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8").trimStart();
const read = (path) => JSON.parse(readText(path));

test("notices cover the crates that ship, not build or test crates", () => {
  const dir = mkdtempSync(join(tmpdir(), "zrzur-notices-"));
  const crate = (name, license, text) => {
    const at = join(dir, name);
    mkdirSync(at, { recursive: true });
    if (text) writeFileSync(join(at, "LICENSE-MIT"), text);
    return { id: name, name, version: "1.0.0", license, manifest_path: join(at, "Cargo.toml") };
  };
  const normal = [{ kind: null, target: null }];
  const metadata = {
    packages: [
      crate("app", "AGPL-3.0-only"),
      crate("a", "MIT", "MIT licence, shared"),
      crate("b", "MIT", "MIT licence, shared"),
      crate("c", "Apache-2.0"),
      crate("builder", "MIT", "build only"),
      crate("tester", "MIT", "test only"),
    ],
    resolve: {
      root: "app",
      nodes: [
        {
          id: "app",
          deps: [
            { pkg: "a", dep_kinds: normal },
            { pkg: "builder", dep_kinds: [{ kind: "build", target: null }] },
            { pkg: "tester", dep_kinds: [{ kind: "dev", target: null }] },
          ],
        },
        {
          id: "a",
          deps: [
            { pkg: "b", dep_kinds: normal },
            { pkg: "c", dep_kinds: normal },
          ],
        },
        { id: "b", deps: [] },
        { id: "c", deps: [] },
      ],
    },
  };
  const shipped = shippedPackages(metadata).map((p) => p.name);
  assert.deepEqual(shipped, ["a", "b", "c"]);
  const { text, missing } = noticesText(shippedPackages(metadata));
  // one text shared by two crates is printed once, naming both
  assert.equal(text.split("MIT licence, shared").length, 2);
  assert.match(text, /Used by: a 1\.0\.0, b 1\.0\.0/);
  assert.deepEqual(missing, ["c 1.0.0"]);
  assert.doesNotMatch(text, /build only|test only/);
});

test("one version: RELEASE.json, package.json and Cargo.toml agree", () => {
  // 26.1.0-beta.3 installers once called themselves beta.1 because only
  // package.json had moved (audit ZR-002)
  const release = read("RELEASE.json");
  const pkgJson = read("package.json");
  assert.match(release.version, /^\d+\.\d+\.\d+(-(alpha|beta|rc)\.\d+)?$/);
  assert.equal(release.version, pkgJson.version, "RELEASE.json and package.json disagree");
  assert.equal(release.targetVersion, release.version, "RELEASE.json targetVersion");
  const cargo = /^version\s*=\s*"([^"]+)"/m.exec(readText("src-tauri/Cargo.toml"))?.[1];
  assert.equal(cargo, release.version, "src-tauri/Cargo.toml names another version");
  // the installers take theirs from package.json
  assert.equal(read("src-tauri/tauri.conf.json").version, "../package.json");
});

test("the Source integrity workflow expects the version in RELEASE.json", () => {
  // a bump of RELEASE.json alone once failed that workflow on main (2026-11-15)
  const release = read("RELEASE.json");
  const workflow = readText(".github/workflows/source-check.yml");
  assert.ok(
    workflow.includes(`assert release['version'] == '${release.version}'`),
    "source-check.yml names another version",
  );
});

test("the release bundles the licence, the notice and the third-party notices", () => {
  const conf = read("src-tauri/tauri.conf.json");
  const resources = conf.bundle.resources;
  assert.equal(resources["../LICENSE"], "LICENSE");
  assert.equal(resources["../NOTICE"], "NOTICE");
  assert.equal(resources["gen/THIRD-PARTY-NOTICES.txt"], "THIRD-PARTY-NOTICES.txt");
  assert.match(conf.build.beforeBuildCommand, /notices/);
});
