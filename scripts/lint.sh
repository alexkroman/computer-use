#!/usr/bin/env bash
# Formatters and linters for every language in the repository.
#
#   scripts/lint.sh         check only; exits 1 if anything is wrong
#   scripts/lint.sh --fix   reformat in place, then lint
#
# A tool that is not installed is skipped with a note, so the hook works on a
# machine that has only the Rust toolchain. CI runs the check mode.
#
# No `mapfile`: macOS ships bash 3.2, where it does not exist, and every file
# list would come back empty with nothing but Rust checked.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1

fix=""
[ "${1:-}" = "--fix" ] && fix=1
failed=()

run() {
  local name="$1"
  shift
  if "$@"; then
    echo "ok    $name"
  else
    echo "FAIL  $name"
    failed+=("$name")
  fi
}

have() {
  command -v "$1" >/dev/null 2>&1 && return 0
  echo "skip  $1 is not installed"
  return 1
}

# Tracked files matching the given patterns, one per line.
tracked() {
  git ls-files -- "$@"
}

# --- Rust -------------------------------------------------------------------
if [ -n "$fix" ]; then
  run "cargo fmt" cargo fmt --all
else
  run "cargo fmt --check" cargo fmt --all -- --check
fi
run "cargo clippy" cargo clippy --quiet --all-targets -- -D warnings

# --- Python -----------------------------------------------------------------
python=()
while IFS= read -r line; do python+=("$line"); done < <(tracked '*.py')
if [ "${#python[@]}" -gt 0 ] && have ruff; then
  if [ -n "$fix" ]; then
    run "ruff format" ruff format --quiet "${python[@]}"
    run "ruff check" ruff check --quiet --fix "${python[@]}"
  else
    run "ruff format --check" ruff format --quiet --check "${python[@]}"
    run "ruff check" ruff check --quiet "${python[@]}"
  fi
fi

# --- Shell ------------------------------------------------------------------
shell=()
while IFS= read -r line; do shell+=("$line"); done < <(tracked '*.sh' '.githooks/*')
if [ "${#shell[@]}" -gt 0 ]; then
  if have shfmt; then
    if [ -n "$fix" ]; then
      run "shfmt" shfmt -i 2 -ci -w "${shell[@]}"
    else
      run "shfmt -d" shfmt -i 2 -ci -d "${shell[@]}"
    fi
  fi
  have shellcheck && run "shellcheck" shellcheck "${shell[@]}"
fi

# --- Swift ------------------------------------------------------------------
swift=()
while IFS= read -r line; do swift+=("$line"); done < <(tracked '*.swift')
if [ "${#swift[@]}" -gt 0 ] && have swift-format; then
  [ -n "$fix" ] && run "swift-format" swift-format format -i "${swift[@]}"
  run "swift-format lint" swift-format lint --strict "${swift[@]}"
fi

# --- Markdown, YAML, JavaScript, CSS, JSON config ----------------------------
if have prettier; then
  other=()
  while IFS= read -r line; do other+=("$line"); done < <(tracked '*.md' '*.yml' '*.yaml' '*.cjs' '*.js' '*.css' '.prettierrc.json')
  if [ "${#other[@]}" -gt 0 ]; then
    if [ -n "$fix" ]; then
      run "prettier" prettier --log-level warn --write "${other[@]}"
    else
      run "prettier --check" prettier --log-level warn --check "${other[@]}"
    fi
  fi
fi

if [ "${#failed[@]}" -gt 0 ]; then
  echo
  echo "Failed: ${failed[*]}"
  [ -z "$fix" ] && echo "Run scripts/lint.sh --fix to reformat, then fix what remains."
  exit 1
fi
