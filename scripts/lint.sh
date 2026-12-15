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

# Sets `files` to the tracked files matching the given patterns.
list() {
  files=()
  while IFS= read -r line; do files+=("$line"); done < <(git ls-files -- "$@")
}

# --- Rust -------------------------------------------------------------------
if [ -n "$fix" ]; then
  run "cargo fmt" cargo fmt --all
else
  run "cargo fmt --check" cargo fmt --all -- --check
fi
run "cargo clippy" cargo clippy --quiet --all-targets -- -D warnings

# --- Python -----------------------------------------------------------------
list '*.py'
if [ "${#files[@]}" -gt 0 ] && have ruff; then
  if [ -n "$fix" ]; then
    run "ruff format" ruff format --quiet "${files[@]}"
    run "ruff check" ruff check --quiet --fix "${files[@]}"
  else
    run "ruff format --check" ruff format --quiet --check "${files[@]}"
    run "ruff check" ruff check --quiet "${files[@]}"
  fi
fi

# --- Shell ------------------------------------------------------------------
list '*.sh' '.githooks/*'
if [ "${#files[@]}" -gt 0 ]; then
  if have shfmt; then
    if [ -n "$fix" ]; then
      run "shfmt" shfmt -i 2 -ci -w "${files[@]}"
    else
      run "shfmt -d" shfmt -i 2 -ci -d "${files[@]}"
    fi
  fi
  have shellcheck && run "shellcheck" shellcheck "${files[@]}"
fi

# --- Swift ------------------------------------------------------------------
list '*.swift'
if [ "${#files[@]}" -gt 0 ] && have swift-format; then
  [ -n "$fix" ] && run "swift-format" swift-format format -i "${files[@]}"
  run "swift-format lint" swift-format lint --strict "${files[@]}"
fi

# --- Markdown, YAML, JavaScript, CSS, JSON config ----------------------------
if have prettier; then
  list '*.md' '*.yml' '*.yaml' '*.cjs' '*.js' '*.css' '.prettierrc.json'
  if [ "${#files[@]}" -gt 0 ]; then
    if [ -n "$fix" ]; then
      run "prettier" prettier --log-level warn --write "${files[@]}"
    else
      run "prettier --check" prettier --log-level warn --check "${files[@]}"
    fi
  fi
fi

if [ "${#failed[@]}" -gt 0 ]; then
  echo
  echo "Failed: ${failed[*]}"
  [ -z "$fix" ] && echo "Run scripts/lint.sh --fix to reformat, then fix what remains."
  exit 1
fi
