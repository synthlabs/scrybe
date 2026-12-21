import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

/**
 * @param {string[]} args
 * @param {string} [input]
 */
function runGit(args, input) {
    return execFileSync("git", ["--literal-pathspecs", ...args], {
        encoding: "utf8",
        input,
        stdio: ["pipe", input ? "inherit" : "pipe", "inherit"],
    });
}

export function preflight(
    internal = process.env.ENABLE_INTERNAL,
    git = runGit,
) {
    if (internal === "1") {
        throw new Error("Unset ENABLE_INTERNAL before running make patch.");
    }

    const status = git([
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--ignore-submodules=untracked",
        "--untracked-files=all",
    ]);
    const conflicts = status
        .split("\0")
        .filter(
            (entry) =>
                entry &&
                (!entry.startsWith("?? ") || entry.startsWith("?? archive/")),
        );
    if (conflicts.length) {
        throw new Error(
            "Commit or stash tracked changes and move untracked files out of archive/ before running make patch.\n" +
                conflicts.join("\n"),
        );
    }
}

export function amendPatch(git = runGit) {
    const committed = git([
        "diff-tree",
        "--root",
        "--no-commit-id",
        "--name-only",
        "--no-renames",
        "--diff-filter=d",
        "-r",
        "-z",
        "HEAD",
    ]).split("\0");
    const changed = new Set(
        git([
            "diff",
            "--name-only",
            "--no-renames",
            "--ignore-submodules=dirty",
            "-z",
            "HEAD",
            "--",
        ]).split("\0"),
    );
    const selected = committed.filter((file) => file && changed.has(file));
    if (!selected.length) return;

    git(
        [
            "commit",
            "--amend",
            "--no-edit",
            "--only",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ],
        selected.join("\0") + "\0",
    );
}

if (
    process.argv[1] &&
    import.meta.url === pathToFileURL(process.argv[1]).href
) {
    try {
        switch (process.argv[2]) {
            case "preflight":
                preflight();
                break;
            case "amend":
                amendPatch();
                break;
            default:
                throw new Error(
                    "Usage: node scripts/patch.mjs preflight|amend",
                );
        }
    } catch (error) {
        console.error(error instanceof Error ? error.message : error);
        process.exitCode = 1;
    }
}
