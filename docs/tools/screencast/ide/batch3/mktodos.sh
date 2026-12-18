#!/bin/bash
# The ledger crate with TODO comments in several files.
set -e
"$(dirname "$0")/mkledger.sh"
cd /tmp/Projects/ledger
cat >> src/main.rs <<'T'

// TODO(ana)!: read the account name from the command line
//   and reject an empty name
T
cat >> src/account.rs <<'T'

// FIXME: withdraw should keep a reason for each entry
// NOTE: amounts are plain f64; money needs a decimal type
T
cat >> src/report.rs <<'T'

// HACK: the width of the line is fixed at two decimals
// TODO: add a report for several accounts
T
