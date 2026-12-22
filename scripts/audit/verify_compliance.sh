#!/bin/bash
# The gate (AUDITING.md). Runs every mechanical check on CODING.md and TESTING.md, then the
# tests, and ends `=== AUDIT PASSED ===` or `=== AUDIT FAILED ===`. Each step is one
# `echo "[...]"` line, so the step list in AUDITING.md can be derived from this file.
set -u
cd "$(dirname "$0")/../.." || exit 1

# A neutral environment. An empty RUSTFLAGS overrides `rustflags` in any cargo
# configuration, the user's included, which could otherwise switch a lint off (Rule 19).
export RUSTFLAGS=""
unset CARGO_ENCODED_RUSTFLAGS CLIPPY_CONF_DIR RUSTDOCFLAGS

ERROR=0
fail() { echo "  FAIL: $*"; ERROR=1; }
# On GitHub Actions the two checks that read files kept on the owner's machine alone, the
# local list of forbidden sources and the personal rules, cannot run; each says so, and the
# run before a push, on that machine, still runs them (brodo ADR-0034).
REMOTE=0
[ "${GITHUB_ACTIONS:-}" = "true" ] && REMOTE=1
# Each compiler error with its location, without the warnings around it.
errors_only() { awk '/^error/ { e = $0; next } e && /^ *--> / { print e; print; e = "" }' | head -40; }
for tool in cargo cargo-deny cargo-mutants cargo-semver-checks betterleaks python3 git; do
    command -v "$tool" >/dev/null 2>&1 || { echo "missing tool: $tool"; exit 1; }
done
# The project's own settings (scripts/audit/project.py).
setting() { python3 scripts/audit/project.py "$1"; }
UNTRUSTED_INPUT=$(setting UNTRUSTED_INPUT)
TARGETS=$(setting TARGETS)
WASM_CRATES=$(setting WASM_CRATES)
SRC_DIRS=$( (find crates -maxdepth 2 -type d -name src 2>/dev/null; [ -d xtask/src ] && echo xtask/src) | sort | tr '\n' ' ')
METADATA=$(cargo metadata --no-deps --format-version 1)
MEMBERS=$(python3 -c "import sys,json;print(' '.join(p['name'] for p in json.load(sys.stdin)['packages']))" <<<"$METADATA")

# A pass is recorded for the commit only when the tree held no change from the gate's start
# to its end, so that `scripts/hooks/pre-push` lets through what the gate ran on (ADR-0056).
clean_at_start=$(git status --porcelain 2>/dev/null)
head_at_start=$(git rev-parse -q --verify HEAD 2>/dev/null)

echo "=== audit ==="

echo "[Toolchain] rust-version, the pin and the running compiler agree..."
pin=$(sed -nE 's/^channel = "([0-9.]+)"/\1/p' rust-toolchain.toml)
stated=$(sed -nE 's/^rust-version = "([0-9.]+)"/\1/p' Cargo.toml)
running=$(rustc --version | awk '{print $2}')
if [ "${pin%.*}" != "$stated" ]; then fail "rust-version $stated, pin $pin"
elif [ "$running" != "$pin" ]; then fail "rustc $running runs, $pin is pinned"
else echo "  PASS ($pin)"; fi

# The versions `audit.yml` installs are the one home of each cargo tool's pin, so that the
# gate on GitHub and on the owner's machine run the same tools (brodo ADR-0034); betterleaks' is
# checked with its scans below.
echo "[Tools] each cargo tool runs the version .github/workflows/audit.yml installs..."
ERROR_BEFORE=$ERROR; ERROR=0
installs=$(sed -nE 's/^ *cargo install --locked (.*)$/\1/p' .github/workflows/audit.yml | head -1)
for tool in cargo-deny cargo-mutants cargo-semver-checks; do
    pinned=$(tr ' ' '\n' <<<"$installs" | sed -nE "s/^$tool@([0-9][0-9.]*)$/\1/p")
    running=$(cargo "${tool#cargo-}" --version 2>/dev/null | awk '{print $2}')
    [ -n "$pinned" ] && [ "$running" = "$pinned" ] \
        || fail "$tool ${running:-none} runs, .github/workflows/audit.yml installs ${pinned:-none}"
    others=$(grep -ohE "$tool@[0-9][0-9.]*" .github/workflows/*.yml | sort -u | grep -vx "$tool@$pinned")
    [ -z "$others" ] || fail "a workflow installs $(tr '\n' ' ' <<<"$others")beside $tool@$pinned"
done
[ $ERROR -eq 0 ] && echo "  PASS ($installs)"
[ $ERROR_BEFORE -eq 0 ] || ERROR=1

echo "[T3] The audit's own checks pass as the tree is and fail on a defect each exists to find..."
python3 scripts/audit/selftest.py || ERROR=1

echo "[Rules 4, 11, 19, 20, L1, L3, L4, V1, V3, V4, T6] Workspace members, lint inheritance, layer order, version, release tags, fuzzer, layout..."
python3 scripts/audit/workspace.py || ERROR=1

echo "[Rules 1, 4, 6, 7, 9, 10, 16, 17, 18, 19, 22] cargo clippy --workspace --all-targets -D warnings..."
clippy_out=$(cargo clippy --workspace --all-targets --quiet -- -D warnings 2>&1)
clippy_status=$?
# clippy.toml paths that resolve to nothing are warnings `-D warnings` does not promote.
if grep -q "does not refer to a" <<<"$clippy_out"; then
    grep -A2 "does not refer to a" <<<"$clippy_out"; fail "clippy.toml names a path that does not exist"
elif [ $clippy_status -ne 0 ]; then
    errors_only <<<"$clippy_out"; fail "clippy"
else echo "  PASS"; fi

# Code behind a cargo feature is linted, and so built, with no default features and with each
# feature alone, not only with the defaults the step above takes.
echo "[Rule 10] cargo clippy with no default features and with each feature alone..."
feature_sets=""; ERROR_BEFORE=$ERROR; ERROR=0
for member in $MEMBERS; do
    features=$(python3 -c "
import sys, json
for p in json.load(sys.stdin)['packages']:
    if p['name'] == '$member':
        print(' '.join(f for f in p['features'] if f != 'default'))" <<<"$METADATA")
    for set in "" $features; do
        if ! out=$(cargo clippy -p "$member" --all-targets --no-default-features \
                ${set:+--features "$set"} --quiet -- -D warnings 2>&1); then
            errors_only <<<"$out"; fail "clippy -p $member --no-default-features ${set:+--features $set}"
        fi
        feature_sets+=" $member[${set:-none}]"
    done
done
[ $ERROR -eq 0 ] && echo "  PASS ($feature_sets )"
[ $ERROR_BEFORE -eq 0 ] || ERROR=1

# Rules 2 and 3 apply to production code only, so they run apart from the clippy step above,
# with every feature, so that a module behind one is read (brodo ADR-0021). One clippy pass
# collects both lint groups in JSON and `lint_filter.py` filters each step (ADR-0038).
# Both warn rather than deny their lints and fail if clippy does not finish: a finding
# that stops the build of one crate would otherwise leave the crates above it unlinted,
# and the step would pass having checked them not at all (brodo ADR-0002).
echo "[Rule 2] No panic in production code..."
CLIPPY_JSON=""
if CLIPPY_JSON=$(cargo clippy --workspace --lib --bins --all-features --quiet --message-format=json -- \
        -W clippy::unwrap_used -W clippy::expect_used -W clippy::panic \
        -W clippy::unreachable -W clippy::todo -W clippy::unimplemented \
        -W clippy::indexing_slicing 2>/dev/null); then
    python3 scripts/audit/lint_filter.py clippy::unwrap_used clippy::expect_used \
        clippy::panic clippy::unreachable clippy::todo clippy::unimplemented <<<"$CLIPPY_JSON" || ERROR=1
else
    CLIPPY_JSON=""
    fail "clippy did not finish on the workspace"
fi

echo "[Rules 2, 4, 15, 18, 19] No assert!, unsafe only in the listed module, no recursion without a stated bound, exceptions only for listed lints..."
python3 scripts/audit/source.py || ERROR=1

echo "[Rule 3] No indexing or slicing in the modules that parse untrusted input..."
checked=""
for module in $UNTRUSTED_INPUT; do
    crate=$(cut -d/ -f2 <<<"$module")
    if [ ! -e "$module" ]; then fail "$module (project.py) does not exist"; continue; fi
    if ! grep -qw "$crate" <<<"$MEMBERS"; then fail "$crate (project.py) is not a member"; continue; fi
    if [ -n "$CLIPPY_JSON" ]; then
        python3 scripts/audit/lint_filter.py --under "$module" \
            clippy::indexing_slicing <<<"$CLIPPY_JSON" || ERROR=1
    else fail "clippy did not finish on $crate"; fi
    checked+=" $module"
done
[ -n "$checked" ] || echo "  PASS (no module is listed in project.py)"

# `String` as `Result`'s own error however its types nest, so that
# `Result<BTreeMap<String, String>, E>` passes, and errors filtered away, each however its
# lines break (brodo ADR-0002).
echo "[Rules 8, 9] No String or anyhow errors in library crates, no errors filtered away..."
python3 scripts/audit/source.py --errors || ERROR=1

echo "[Rule 10] cargo fmt --all --check..."
if cargo fmt --all --check >/dev/null 2>&1; then echo "  PASS"
else cargo fmt --all --check 2>&1 | grep '^Diff in' | sort -u; fail "run 'cargo fmt --all'"; fi

# Rule 12: a crate that compiles C pulls `cc`. A tree cargo cannot give fails, rather than
# passing as one without `cc` (brodo ADR-0005).
echo "[Rule 12] No dependency compiles C ($TARGETS)..."
c_builders=""; ERROR_BEFORE=$ERROR; ERROR=0
for member in $MEMBERS; do
    for triple in $TARGETS; do
        if ! tree=$(cargo tree -p "$member" --target "$triple" --all-features --edges normal,build \
                --prefix none 2>&1); then
            fail "cargo tree -p $member --target $triple"
        elif grep -q '^cc v' <<<"$tree"; then
            c_builders+=" $member($triple)"
        fi
    done
done
[ -z "$c_builders" ] || fail "these pull cc:$c_builders (cargo tree -p <crate> --target <triple> -i cc)"
[ $ERROR -eq 0 ] && echo "  PASS"
[ $ERROR_BEFORE -eq 0 ] || ERROR=1

echo "[Wasm] WebAssembly build ($WASM_CRATES) and browser example..."
wasm_c=""; wasm_flags=(); ERROR_BEFORE=$ERROR; ERROR=0
for member in $WASM_CRATES; do
    wasm_flags+=(-p "$member")
    if ! tree=$(cargo tree -p "$member" --target wasm32-unknown-unknown --all-features --edges normal,build \
            --prefix none 2>&1); then
        fail "cargo tree -p $member --target wasm32-unknown-unknown"
    elif grep -q '^cc v' <<<"$tree"; then
        wasm_c+=" $member"
    fi
done
if ! out=$(cargo clippy "${wasm_flags[@]}" --target wasm32-unknown-unknown --quiet -- -D warnings 2>&1); then
    errors_only <<<"$out"; fail "clippy ($WASM_CRATES) --target wasm32-unknown-unknown"
fi
if ! out=$(cargo clippy -p viskit-render --example web --target wasm32-unknown-unknown --quiet -- -D warnings 2>&1); then
    errors_only <<<"$out"; fail "clippy -p viskit-render --example web --target wasm32-unknown-unknown"
fi
[ -z "$wasm_c" ] || fail "these pull cc on wasm32:$wasm_c"
[ $ERROR -eq 0 ] && echo "  PASS"
[ $ERROR_BEFORE -eq 0 ] || ERROR=1

echo "[T1] Tests: no test file in src/, and #[ignore] only as needing what the repository lacks..."
stray=$([ -n "$SRC_DIRS" ] && find $SRC_DIRS \( -name '*_test.rs' -o -name '*_tests.rs' -o -name 'test_*.rs' \
    -o -name 'tests.rs' -o -name 'test.rs' \) 2>/dev/null)
[ -z "$stray" ] || { echo "$stray"; fail "test files in src/"; }
# An ignore written directly or under `cfg_attr`, however its lines break, in any target.
python3 scripts/audit/source.py --ignores || ERROR=1

echo "[Docs, S3] Language, tense, links, ADR index, provenance record, rustdoc..."
python3 scripts/audit/documents.py || ERROR=1
if ! out=$(RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --quiet 2>&1); then
    echo "$out" | head -20; fail "cargo doc"
fi

echo "[T11] Every mutant excluded as equivalent says why, and still exists..."
python3 scripts/audit/mutants.py || ERROR=1

echo "[V9] From 1.0, no break of the last release's API or of an application's command line beyond what the version allows..."
python3 scripts/audit/semver.py || ERROR=1

echo "[Rule 13] cargo deny check (licences, advisories, bans, sources)..."
if out=$(cargo deny check 2>&1); then echo "  PASS"
else echo "$out" | grep -E "^error" | head -20; fail "cargo deny"; fi

echo "[S1] The local list of forbidden sources the guard reads..."
if [ $REMOTE -eq 1 ]; then echo "  SKIPPED on GitHub Actions: the list stays on the owner's machine"
else python3 scripts/hooks/provenance_guard.py --check || ERROR=1; fi

echo "[Rules 14, L2] Secrets, personal data and paths outside the project..."
ERROR_BEFORE=$ERROR; ERROR=0
[ "$(git config core.hooksPath)" = "scripts/hooks" ] \
    || fail "the commit hooks are not installed: git config core.hooksPath scripts/hooks"
# The version `audit.yml` installs is the one that runs here, so that the gate on GitHub and
# on the owner's machine read `.betterleaks.toml` alike (brodo ADR-0034).
pinned=$(sed -nE 's#.*/releases/download/v([0-9][0-9.]*)/betterleaks_.*#\1#p' .github/workflows/audit.yml | head -1)
running=$(betterleaks version 2>&1 | head -1)
[ -n "$pinned" ] && [ "$running" = "$pinned" ] \
    || fail "betterleaks ${running:-none} runs, .github/workflows/audit.yml installs ${pinned:-none}"
# betterleaks reads `.betterleaks.toml` only when given it (`-c`), from 1.10.0, so every
# scan by the project's rules names it, and the project's rules are counted beyond the
# default ones its `[extend]` loads (brodo ADR-0003).
count() { betterleaks config check "$@" 2>&1 | sed -nE 's/^OK: ([0-9]+) rules.*/\1/p'; }
default=$(count); rules=$(count -c .betterleaks.toml)
[ "${rules:-0}" -gt "${default:-0}" ] \
    || fail "betterleaks loaded ${rules:-no} rules from .betterleaks.toml, its default ${default:-none}; is [extend] or a rule of the project's missing?"
betterleaks dir . --no-banner --redact -c .betterleaks.toml >/dev/null 2>&1 \
    || fail "betterleaks: run 'betterleaks dir . --no-banner --redact -c .betterleaks.toml'"
# betterleaks' default allow-list skips paths by name (`node_modules/`, `.svg`, …); read
# through standard input, every text file git would commit, and every text blob of the
# history, is scanned whatever its name (brodo ADR-0003). Dumped once under `target/` and
# reused for both `.betterleaks.toml` and `$PERSONAL` (ADR-0038).
LEAK_DUMP=target/audit-leak-input.tmp
mkdir -p target
{ python3 scripts/audit/leak_input.py --tree; python3 scripts/audit/leak_input.py --history; } > "$LEAK_DUMP"
betterleaks stdin --no-banner --redact -c .betterleaks.toml < "$LEAK_DUMP" >/dev/null 2>&1 \
    || fail "a secret or a path outside the project, read through standard input: run '(python3 scripts/audit/leak_input.py --tree; python3 scripts/audit/leak_input.py --history) | betterleaks stdin -c .betterleaks.toml'"
out=$(python3 scripts/audit/paths.py) || { echo "$out"; ERROR=1; }
# The commits the hooks may have been skipped for: on GitHub those a push brought
# (`$COMMIT_RANGE`, set by the workflow), here those not yet pushed. Each is held to the
# commit-msg check, and every message to the project's rules (brodo ADR-0003).
range="${COMMIT_RANGE:-}"
if [ -z "$range" ] && git rev-parse -q --verify '@{upstream}' >/dev/null; then range='@{upstream}..HEAD'; fi
case "$range" in 0000000000000000000000000000000000000000..*) range="${range#*..}^!";; esac
if [ -n "$range" ] && git rev-parse --verify -q HEAD >/dev/null; then
    commits=$(git rev-list "$range")
    if [ -n "$commits" ]; then
        # shellcheck disable=SC2086
        out=$(python3 scripts/hooks/commit_msg_check.py --commits $commits) \
            || { echo "$out"; fail "a commit made breaks the commit-msg check"; }
    fi
fi
if git rev-parse --verify -q HEAD >/dev/null; then
    git log --format='%B' | betterleaks stdin --no-banner --redact -c .betterleaks.toml >/dev/null 2>&1 \
        || fail "a secret or a path outside the project in a commit message"
fi
PERSONAL="${PERSONAL_LEAKS:-$HOME/.config/betterleaks/personal.toml}"
if [ $REMOTE -eq 1 ]; then
    echo "  SKIPPED on GitHub Actions: the personal rules stay on the owner's machine"
    if git rev-parse --verify -q HEAD >/dev/null; then
        betterleaks git . --no-banner --redact -c .betterleaks.toml >/dev/null 2>&1 \
            || fail "a secret or a path outside the project in the history"
    fi
elif [ ! -f "$PERSONAL" ]; then
    fail "no personal rules at \$PERSONAL_LEAKS or the default (AUDITING.md §2)"
else
    # The personal rules hold no allow-list, so the tree is read through one that extends
    # them with `.betterleaks.toml`'s, skipping the git-ignored output as every other scan
    # of the tree does (ADR-0014, amended).
    PERSONAL_TREE=target/audit-personal-tree.toml
    { printf '[extend]\npath = "%s"\n\n' "$PERSONAL"
      awk '/^\[\[allowlists\]\]/ {on = 1} /^\[/ && !/^\[\[allowlists\]\]/ {on = 0} on' .betterleaks.toml
    } > "$PERSONAL_TREE"
    [ "$(count -c "$PERSONAL_TREE")" = "$(count -c "$PERSONAL")" ] \
        || fail "$PERSONAL_TREE loads $(count -c "$PERSONAL_TREE") rules, the personal rules $(count -c "$PERSONAL")"
    betterleaks dir . --no-banner --redact -c "$PERSONAL_TREE" >/dev/null 2>&1 \
        || fail "personal data in the working tree"
    rm -f "$PERSONAL_TREE"
    betterleaks stdin --no-banner --redact -c "$PERSONAL" < "$LEAK_DUMP" >/dev/null 2>&1 \
        || fail "personal data, read through standard input"
    if git rev-parse --verify -q HEAD >/dev/null; then
        # The history too: a commit made with --no-verify skipped the hooks.
        betterleaks git . --no-banner --redact -c .betterleaks.toml >/dev/null 2>&1 \
            || fail "a secret or a path outside the project in the history"
        betterleaks git . --no-banner --redact -c "$PERSONAL" >/dev/null 2>&1 \
            || fail "personal data in the history"
        git log --format='%an%n%ae%n%cn%n%ce%n%B' \
            | betterleaks stdin --no-banner --redact -c "$PERSONAL" >/dev/null 2>&1 \
            || fail "personal data in a commit message or author"
    fi
fi
rm -f "$LEAK_DUMP"
[ $ERROR -eq 0 ] && echo "  PASS"
[ $ERROR_BEFORE -eq 0 ] || ERROR=1

echo "[Gate] cargo test --workspace --all-features..."
if out=$(cargo test --workspace --all-features --quiet 2>&1); then
    echo "  PASS ($(grep -oE 'test result: ok\. [0-9]+ passed' <<<"$out" \
        | awk '{s += $4} END {print s + 0}') tests)"
else echo "$out" | grep -E "^test .* FAILED|^error|panicked" | head -20; fail "cargo test"; fi

# VTK reads back every file a writer makes (TESTING.md T13): the oracle must be installed at
# the version its script names, on the owner's machine and on GitHub Actions alike, where
# `audit.yml` installs it (ADR-0010).
echo "[T13] The Oracle-tier tests, VTK reading back what viskit writes..."
VTK_PY=out/vtk-venv/bin/python
if [ ! -x "$VTK_PY" ]; then fail "no $VTK_PY: install VTK's Python as TESTING.md §3 says"
elif ! version=$("$VTK_PY" -I scripts/audit/vtk_oracle.py --check 2>&1); then fail "$version"
elif out=$(cargo test --workspace --all-features --quiet -- --ignored oracle_ 2>&1); then
    echo "  PASS ($(grep -oE 'test result: ok\. [0-9]+ passed' <<<"$out" \
        | awk '{s += $4} END {print s + 0}') tests, $version)"
else echo "$out" | grep -E "^test .* FAILED|^error|panicked" | head -20; fail "the oracle"; fi

echo "[Python] Python bindings (python/): format, clippy, Rule 12, Rule 13, maturin and pytest..."
ERROR_BEFORE=$ERROR; ERROR=0
if ! cargo fmt --manifest-path python/Cargo.toml --check >/dev/null 2>&1; then
    cargo fmt --manifest-path python/Cargo.toml --check 2>&1 | grep '^Diff in' | sort -u
    fail "run 'cargo fmt --manifest-path python/Cargo.toml'"
fi
if ! out=$(cargo clippy --manifest-path python/Cargo.toml --all-targets --quiet -- -D warnings 2>&1); then
    errors_only <<<"$out"; fail "clippy python/Cargo.toml"
fi
if ! tree=$(cargo tree --manifest-path python/Cargo.toml --edges normal,build --prefix none 2>&1); then
    fail "cargo tree python/Cargo.toml"
elif grep -q '^cc v' <<<"$tree"; then
    fail "python/Cargo.toml pulls cc (Rule 12)"
fi
if ! out=$(cargo deny --manifest-path python/Cargo.toml check 2>&1); then
    echo "$out" | grep -E "^error" | head -20; fail "cargo deny python/Cargo.toml"
fi
MATURIN_BIN=out/vtk-venv/bin/maturin
PYTEST_BIN=out/vtk-venv/bin/pytest
pinned_maturin=$(sed -nE 's/.*maturin==([0-9][0-9.]*).*/\1/p' .github/workflows/audit.yml | head -1)
pinned_pytest=$(sed -nE 's/.*pytest==([0-9][0-9.]*).*/\1/p' .github/workflows/audit.yml | head -1)
running_maturin=$("$MATURIN_BIN" --version 2>/dev/null | awk '{print $2}')
running_pytest=$("$PYTEST_BIN" --version 2>/dev/null | awk '{print $2}')
if [ ! -x "$MATURIN_BIN" ] || [ -z "$pinned_maturin" ] || [ "$running_maturin" != "$pinned_maturin" ]; then
    fail "maturin ${running_maturin:-none} runs in out/vtk-venv, .github/workflows/audit.yml installs ${pinned_maturin:-none}"
elif [ ! -x "$PYTEST_BIN" ] || [ -z "$pinned_pytest" ] || [ "$running_pytest" != "$pinned_pytest" ]; then
    fail "pytest ${running_pytest:-none} runs in out/vtk-venv, .github/workflows/audit.yml installs ${pinned_pytest:-none}"
elif ! out=$(VIRTUAL_ENV="$PWD/out/vtk-venv" "$MATURIN_BIN" develop --manifest-path python/Cargo.toml --quiet 2>&1); then
    echo "$out" | tail -20; fail "maturin develop python/Cargo.toml"
elif out=$(PYTHONDONTWRITEBYTECODE=1 "$PYTEST_BIN" -p no:cacheprovider -q python/tests 2>&1); then
    passed=$(grep -oE '[0-9]+ passed' <<<"$out" | tail -1)
    [ $ERROR -eq 0 ] && echo "  PASS (${passed:-ok}, maturin@$running_maturin pytest@$running_pytest)"
else
    echo "$out" | tail -20; fail "pytest python/tests"
fi
[ $ERROR_BEFORE -eq 0 ] || ERROR=1

echo "[T2] Every test is in its crate's test-list.txt, and every listed test exists..."
python3 scripts/audit/tests.py || ERROR=1

if [ $ERROR -ne 0 ]; then echo "=== AUDIT FAILED ==="; exit 1; fi
if [ -z "$clean_at_start" ] && [ -n "$head_at_start" ] && [ -z "$(git status --porcelain)" ] \
        && [ "$(git rev-parse HEAD)" = "$head_at_start" ]; then
    mkdir -p target/gate-passed && : >"target/gate-passed/$head_at_start"
    echo "  Recorded a pass at $head_at_start for scripts/hooks/pre-push"
else
    echo "  No pass recorded: the tree changed or held changes, so a push of HEAD is refused"
fi
echo "=== AUDIT PASSED ==="
