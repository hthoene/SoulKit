#!/usr/bin/env bash
# Speed of the core. Arguments go to the benchmarks, such as a part of a name.
set -euo pipefail
. "$(dirname "$0")/env.sh"

cargo bench --locked --workspace --benches -- "$@"
