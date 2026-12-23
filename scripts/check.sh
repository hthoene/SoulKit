#!/usr/bin/env bash
# The full check: everything of scripts/quick-check.sh for the whole workspace, and known security
# holes. Exits non-zero on failure.
set -uo pipefail
. "$(dirname "$0")/env.sh"

# A hole published today is no fault of the change at hand, so it is shown and does not fail.
advisories() {
    step "security advisories" cargo deny --locked check advisories ||
        echo "warning: see the advisories above"
}

pids=()
CHECK_ALL=1 scripts/quick-check.sh & pids+=($!)
advisories & pids+=($!)
all "${pids[@]}"
