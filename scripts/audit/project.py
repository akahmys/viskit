"""The project's own settings for the audit: the one file to edit when the crates change.

A crate is named by its package name, and its directory under `crates/` has the same name.
Changing this file is changing a rule (AGENTS.md, "Changing the rules").
"""

from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent

# CODING.md Rule 11. A crate may depend only on crates earlier in this list. A crate is
# added in the commit that creates it, in the order ARCHITECTURE.md §4 draws: viskit-core,
# viskit-io, viskit-brodo, viskit-filters, viskit-render, viskit-pipeline, viskit.
LAYERS: list[str] = ["viskit-core", "viskit-io", "viskit-brodo", "viskit-filters", "viskit-render", "viskit-pipeline", "viskit"]

# Tooling may depend on anything, and nothing may depend on it (Rule 11).
TOOLS = ["xtask"]

# Application crates: they may print (Rule 18) and use `anyhow` or `String` errors (Rule 8).
# `xtask` is always one. Their tests also hold their command line from 1.0 (TESTING.md V9).
APPLICATIONS: list[str] = []

# Modules that parse untrusted bytes (a file), as directories or files under
# `crates/<crate>/src/`. Indexing and slicing are banned in them (Rule 3), and their crate
# is fuzzed (TESTING.md T6). A module is listed in the commit that creates it (brodo ADR-0009).
UNTRUSTED_INPUT: list[str] = ["crates/viskit-io/src/read"]  # ADR-0013

# The one file allowed to contain `unsafe` (Rule 4): none, until an ADR names one. At most
# one entry.
UNSAFE_MODULES: list[str] = []

# Files outside it that may call the one `unsafe fn` that module offers, written as
# `UNSAFE_CALL` matches: there alone, `unsafe` may appear, and only so (Rule 4).
UNSAFE_CALLERS: list[str] = []

# The call `UNSAFE_CALLERS` may make, as a regular expression, or None while there is none.
UNSAFE_CALL = None

# Directories for output and the environments tools build (CODING.md L2): git-ignored,
# skipped by the document and path scans and by betterleaks; `paths.py` holds the three
# to this list.
OUTPUT_DIRS = ["target", "out"]

# Where cargo-fuzz builds and keeps its corpus, findings and coverage (TESTING.md T6),
# held to the same two lists by `paths.py`, since the fuzzer's random inputs can look like
# secrets to betterleaks (ADR-0014).
FUZZ_DIRS = ["fuzz/target", "fuzz/corpus", "fuzz/artifacts", "fuzz/coverage"]

# The files that state or enforce a rule, as paths from the root (AGENTS.md, "Changing the
# rules"): a commit touching one names an ADR it stages (`commit_msg_check.py`), and every
# path AGENTS.md names there is one (`documents.py`). Cargo.toml's lint levels are a rule
# too, read from its diff.
RULE_FILES = (
    r"^(AGENTS|PLANNING|CODING|TESTING|AUDITING)\.md$"
    r"|^(clippy|rustfmt|rust-toolchain|deny)\.toml$|^\.betterleaks\.toml$"
    r"|^scripts/(audit|hooks)/|^\.claude/settings\.json$|^\.agents/hooks\.json$|^\.github/workflows/"
    r"|^\.cargo/mutants\.toml$"
)

# The targets the project is built for (Rule 12). Adding one is a claim that it is.
TARGETS = ["aarch64-apple-darwin", "x86_64-unknown-linux-gnu"]

# Crates verified on `wasm32-unknown-unknown` (ADR-0028, ADR-0029); `viskit-brodo` is excluded
# because `brodo` compiles for 64-bit targets alone.
WASM_CRATES: list[str] = ["viskit-core", "viskit-io", "viskit-filters", "viskit-render", "viskit-pipeline", "viskit"]  # ADR-0028, ADR-0029, ADR-0035, ADR-0040


def crate_of(path: str) -> str:
    """The crate a path under `crates/<crate>/src/` belongs to."""
    return path.split("/")[1]


if __name__ == "__main__":
    import sys

    # `python3 scripts/audit/project.py NAME` prints a setting space-separated, for the shell.
    print(" ".join(globals()[sys.argv[1]]))
