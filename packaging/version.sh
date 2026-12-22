#!/usr/bin/env bash
# Prints the version to package: the tag without "v" on a tag build, else the Cargo.toml version (manual runs).
set -euo pipefail
if [ "${GITHUB_REF_TYPE:-}" = tag ]; then echo "${GITHUB_REF_NAME#v}"; else
  sed -n 's/^version = "\(.*\)"/\1/p' "$(dirname "$0")/../Cargo.toml" | head -1; fi
