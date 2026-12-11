#!/bin/sh
# A stand-in plan tool: prints the invented flow document, exits with the
# code in `flow-exit` beside it (default 0), and logs its arguments.
here=$(dirname "$0")
echo "$*" >> "$here/flow-calls"
code=$(cat "$here/flow-exit" 2>/dev/null || echo 0)
[ "$code" = 2 ] && { echo "cannot read the playlists file" >&2; exit 2; }
cat "$here/flow.json"
exit "$code"
