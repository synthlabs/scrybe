import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
    copyFileSync,
    existsSync,
    mkdirSync,
    mkdtempSync,
    readFileSync,
    rmSync,
    writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { onTestFinished, test, vi } from "vitest";
import { amendPatch, preflight } from "../../scripts/patch.mjs";

test("preflight rejects internal mode before inspecting the checkout", () => {
    const git = vi.fn();
    assert.throws(() => preflight("1", git), /Unset ENABLE_INTERNAL/);
    assert.equal(git.mock.calls.length, 0);
});

test("preflight allows a clean checkout and unrelated untracked files", () => {
    preflight("", () => "");
    preflight("0", () => "?? local notes.md\0?? archive-copy/test.md\0");
});

test.each(["M  staged", " M edited", " D deleted", "?? archive/nested/new.md"])(
    "preflight rejects %s",
    (entry) => {
        assert.throws(
            () => preflight("", () => "?? notes.md\0" + entry + "\0"),
            (error: Error) => error.message.endsWith(entry),
        );
    },
);

test("amend passes only changed HEAD paths as literal NUL-delimited names", () => {
    const selected = "package.json\0:(glob)*.ts\0a b[1]\n日本語\0";
    const git = vi
        .fn()
        .mockReturnValueOnce(selected + "unchanged.md\0")
        .mockReturnValueOnce("unrelated.ts\0" + selected);
    amendPatch(git);
    assert.ok(git.mock.calls[0][0].includes("--diff-filter=d"));
    assert.deepEqual(git.mock.calls[2], [
        [
            "commit",
            "--amend",
            "--no-edit",
            "--only",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ],
        selected,
    ]);
});

test("amend skips a clean release even with unrelated formatting changes", () => {
    const git = vi
        .fn()
        .mockReturnValueOnce("package.json\0")
        .mockReturnValueOnce("README.md\0");
    amendPatch(git);
    assert.equal(git.mock.calls.length, 2);
});

test.each(["status", "diff-tree", "diff", "commit"])(
    "propagates git %s errors",
    (command) => {
        const git = ([action]: string[]) => {
            if (action === command) throw new Error("git failed");
            return "package.json\0";
        };
        assert.throws(
            () => (command === "status" ? preflight("", git) : amendPatch(git)),
            /git failed/,
        );
    },
);

const make = spawnSync("make", ["--version"], { encoding: "utf8" });
const makeTest = test.skipIf(!make.stdout?.includes("GNU Make"));

function makeFixture() {
    const dir = mkdtempSync(join(tmpdir(), "scrybe patch (test)-"));
    onTestFinished(() => rmSync(dir, { recursive: true, force: true }));
    mkdirSync(join(dir, "utils/packaging/tauri"), { recursive: true });
    mkdirSync(join(dir, "scripts"));
    copyFileSync("Makefile", join(dir, "Makefile"));
    writeFileSync(join(dir, "utils/packaging/tauri/tauri.mk"), "");
    writeFileSync(
        join(dir, "scripts/patch.mjs"),
        [
            'import { appendFileSync, writeFileSync } from "node:fs";',
            "const step = process.argv[2];",
            'appendFileSync("steps", step + "\\n");',
            'if (step === "patch") writeFileSync("files", process.env.PATCH_FILES);',
            "if (process.env.FAIL_STEP === step) process.exitCode = 1;",
        ].join("\n"),
    );

    return (args: string[], fail = "") => {
        const result = spawnSync(
            "make",
            ["patch", "FORMAT_CMD=node scripts/patch.mjs format", ...args],
            {
                cwd: dir,
                encoding: "utf8",
                env: {
                    ...process.env,
                    MAKEFLAGS: "",
                    MFLAGS: "",
                    FAIL_STEP: fail,
                },
            },
        );
        const read = (file: string) =>
            existsSync(join(dir, file))
                ? readFileSync(join(dir, file), "utf8").trim().split(/\s+/)
                : [];
        return { result, steps: read("steps"), files: read("files") };
    };
}

const stubPatch = "PATCH_CMD=node scripts/patch.mjs patch";
const stages = ["preflight", "patch", "format", "amend"];

makeTest("make patch runs in order with the public release file list", () => {
    const { result, steps, files } = makeFixture()([stubPatch]);
    assert.equal(result.status, 0, result.stdout + result.stderr);
    assert.deepEqual(steps, stages);
    assert.deepEqual(files, [
        "package.json",
        "Cargo.lock",
        "src-tauri/Cargo.toml",
        "src-tauri/tauri.conf.json",
        "SUMRY.md",
        "archive/",
        "src/lib/bindings.ts",
    ]);
});

for (const [index, stage] of stages.entries()) {
    makeTest("make patch stops on failure in " + stage, () => {
        const { result, steps } = makeFixture()([stubPatch], stage);
        assert.notEqual(result.status, 0);
        assert.deepEqual(steps, stages.slice(0, index + 1));
    });
}

for (const [os, script] of [
    ["Windows_NT", "patch.ps1"],
    ["Linux", "patch.sh"],
]) {
    makeTest(
        "make -n patch selects " + script + " without running any step",
        () => {
            const { result, steps } = makeFixture()(["-n", "OS=" + os]);
            assert.equal(result.status, 0, result.stdout + result.stderr);
            assert.ok(result.stdout.includes("/utils/scripts/" + script + '"'));
            assert.deepEqual(steps, []);
        },
    );
}
