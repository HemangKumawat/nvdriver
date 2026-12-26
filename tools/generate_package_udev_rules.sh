#!/bin/bash
# SPDX-License-Identifier: MIT
# Render the same legacy-alias rules used by install.sh, without installing.
set -euo pipefail
source "$(dirname -- "$0")/install_host_helpers.sh"
rules=$(nvdriver_udev_rules 1)
# Refuse empty/comment-only or malformed output before publishing any bytes.
printf '%s\n' "$rules" | awk '
  /^# Managed by nvdriver / { headers++ }
  !/^[[:space:]]*(#|$)/ { lines++ }
  END { if (headers != 1 || lines == 0) exit 1 }
'
printf '%s\n' "$rules" | sed 's/^# Managed by nvdriver .*/# Managed by nvdriver-dkms (generated from shared installer policy)/'
