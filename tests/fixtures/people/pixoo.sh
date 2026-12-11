#!/bin/sh
# A stand-in Pixoo tool for the comments and People tests: social/v1 plus
# `pixoo community`'s own follower lists, for invented people. Beside it:
# `mode` (signin: no thread can be read) and
# `calls` (every call, one per line).
here=$(dirname "$0")
echo "$*" >> "$here/calls"
mode=$(cat "$here/mode" 2>/dev/null || echo ok)
case "$*" in
  "info --json")
    echo '{"schema":"cli-info/v1","name":"pixoo","version":"1.0.0","profiles":["social/v1"]}' ;;
  "community comments list --json -- "*)
    post=${6}
    if [ "$mode" = signin ]; then
      echo '{"error":{"code":"auth","message":"the sign-in was refused","remedy":"pixoo auth login"}}'; exit 3
    fi
    [ -f "$here/thread-$post.json" ] || { echo '{"error":{"code":"upstream","message":"no answer for that post"}}'; exit 5; }
    cat "$here/thread-$post.json" ;;
  "community followers --json") cat "$here/followers.json" ;;
  "community following --json") cat "$here/following.json" ;;
  *) exit 2 ;;
esac
