import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync, copyFileSync, createReadStream, mkdirSync, mkdtempSync,
  readdirSync, rmSync, statSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { projectRoot, resolveVersion } from "./version.mjs";

function platform(target) {
  if (target !== undefined && !/^[\w.]+(?:-[\w.]+)+$/u.test(target)) {
    throw new Error("Expected a Cargo target triple");
  }
  const parts = target?.split("-") ?? [process.platform];
  const osName = parts.includes("windows") || parts.includes("win32") ? "windows"
    : parts.includes("darwin") ? "macos"
    : parts.includes("linux") ? "linux" : undefined;
  if (!osName) throw new Error(`Unsupported platform: ${target ?? process.platform}`);
  const cpu = target ? parts[0] : process.arch;
  const aliases = new Map([
    ["x86_64", "x64"], ["aarch64", "arm64"], ["i686", "x86"], ["i586", "x86"], ["ia32", "x86"],
  ]);
  return { osName, arch: aliases.get(cpu) ?? cpu };
}

function readme(windows) {
  const intro = `Popper CPUI portable

CPUI renders natively on the CPU. WebView2 is not required.
Extract the entire archive into a writable folder.
`;
  return intro + (windows ? `
Run popper.exe. Keep portable.flag beside it to store config and logs
in the config and logs folders next to popper.exe.
To override portable.flag, exit Popper and specify an absolute path:
  .\\popper.exe --data-dir "D:\\Popper Data"

To import installed settings (v18), exit all Popper instances and run
.\\Import-InstalledSettings.ps1 in PowerShell before the first launch.
It will not overwrite an existing config folder. Keep backups private
because config may contain API keys and their decryption key.
` : `
Open a terminal in the extracted folder and run ./popper.
If needed, run chmod +x ./popper first.

  ./popper --settings            Open settings
  ./popper --quick-ask           Open Quick Ask
  ./popper --demo-toolbar        Show the demo toolbar
  ./popper --no-single-instance  Disable the single-instance check
`);
}

function compress(staging, archive, format) {
  rmSync(archive, { force: true });
  const entries = readdirSync(staging).sort();
  if (format === "tar.gz") {
    execFileSync("tar", ["-czf", archive, "-C", staging, ...entries], { stdio: "inherit" });
  } else if (process.platform === "win32") {
    execFileSync("powershell.exe", ["-NoProfile", "-Command",
      "$ErrorActionPreference = 'Stop'; Compress-Archive -Path ./* -DestinationPath $env:POPPER_ARCHIVE -CompressionLevel Optimal -Force",
    ], { cwd: staging, env: { ...process.env, POPPER_ARCHIVE: archive }, stdio: "inherit" });
  } else {
    execFileSync("zip", ["-rq", archive, ...entries], { cwd: staging, stdio: "inherit" });
  }
}

async function main() {
  const { values } = parseArgs({ options: {
    help: { type: "boolean", short: "h" },
    build: { type: "boolean" },
    xwin: { type: "boolean" },
    profile: { type: "string", default: "release" },
    target: { type: "string" },
    "release-dir": { type: "string" },
    "out-dir": { type: "string" },
    format: { type: "string" },
  } });
  if (values.help) {
    console.log(`Usage: node scripts/package-cpui-portable.mjs [--build] [--xwin] [--profile release|debug]
  [--target <triple>] [--release-dir <dir>] [--out-dir <dir>] [--format zip|tar.gz]
Use --xwin with --build to run cargo xwin build (automatic for Windows cross-builds).
Defaults: release, host platform, dist under the project root,
zip for Windows and tar.gz elsewhere.`);
    return;
  }

  const { profile, target } = values;
  const { osName, arch } = platform(target);
  const windows = osName === "windows";
  const format = values.format ?? (windows ? "zip" : "tar.gz");
  if (!["release", "debug"].includes(profile)) throw new Error("Expected --profile release or debug");
  if (!["zip", "tar.gz"].includes(format)) throw new Error("Expected --format zip or tar.gz");
  const { version } = resolveVersion();
  const releaseDir = resolve(values["release-dir"] ??
    resolve(projectRoot, process.env.CARGO_TARGET_DIR || "target", target ?? "", profile));
  const output = resolve(values["out-dir"] ?? join(projectRoot, "dist"));
  const label = windows ? arch : `${osName}-${arch}`;
  const archive = join(output, `Popper-CPUI_${version}_${label}-portable.${format}`);

  if (values.build) {
    const args = ["build", "-p", "popper-cpui", "--bin", "popper"];
    if (values.xwin || (windows && process.platform !== "win32")) args.unshift("xwin");
    if (profile === "release") args.push("--release");
    if (target) args.push("--target", target);
    execFileSync("cargo", args, { cwd: projectRoot, stdio: "inherit" });
  }
  const binary = windows ? "popper.exe" : "popper";
  const source = join(releaseDir, binary);
  const info = statSync(source, { throwIfNoEntry: false });
  if (!info?.isFile() || !info.size) throw new Error(`Missing or invalid executable: ${source}`);

  mkdirSync(output, { recursive: true });
  const staging = mkdtempSync(join(tmpdir(), "popper-cpui-"));
  try {
    const dest = join(staging, binary);
    copyFileSync(source, dest);
    if (!windows) chmodSync(dest, 0o755);
    const files = ["LICENSE", "licenses/THIRD_PARTY_NOTICES.md", "licenses/LICENSE.selection-hook"];
    if (windows) files.push("apps/windows/portable/Import-InstalledSettings.ps1");
    for (const file of files) {
      copyFileSync(join(projectRoot, file), join(staging, basename(file)));
    }
    if (windows) writeFileSync(join(staging, "portable.flag"), "");
    writeFileSync(join(staging, "README.txt"), readme(windows));
    compress(staging, archive, format);

    const hash = createHash("sha256");
    for await (const chunk of createReadStream(archive)) hash.update(chunk);
    const digest = hash.digest("hex");
    writeFileSync(archive + ".sha256", `${digest}  ${basename(archive)}\n`);
    const executable = join(output, binary);
    if (resolve(source) !== resolve(executable)) {
      copyFileSync(source, executable);
      if (!windows) chmodSync(executable, 0o755);
    }
    console.log("Executable:", executable);
    console.log(`Archive: ${archive} (${statSync(archive).size} bytes)`);
    console.log("Checksum:", archive + ".sha256");
    console.log("SHA-256:", digest);
    console.log("Files:", readdirSync(staging).sort().join(", "));
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
