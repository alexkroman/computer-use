#!/usr/bin/env bash
# Points this clone at the repository's hooks (.githooks/pre-commit).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1
git config core.hooksPath .githooks
echo "Hooks enabled: .githooks/pre-commit runs scripts/lint.sh --fix before each commit."
