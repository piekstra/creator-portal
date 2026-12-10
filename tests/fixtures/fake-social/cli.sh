#!/bin/sh
# A stand-in social/v1 CLI for the inbox tests. Its state sits beside it:
# `answered` (a reply of ours is in the thread), `mode` (how a real reply
# ends: ok, lost, refused, denied) and `calls` (every call, one per line).
here=$(dirname "$0")
echo "$*" >> "$here/calls"
case "$1 $2" in
  "info --json")
    echo '{"schema":"cli-info/v1","name":"fake","version":"1.0.0","profiles":["social/v1"]}' ;;
  "comments list")
    if [ -f "$here/answered" ]; then cat "$here/thread-answered.json"; else cat "$here/thread.json"; fi ;;
  "comments reply")
    case " $* " in *" --dry-run "*) cat "$here/reply-dry.json"; exit 0 ;; esac
    mode=$(cat "$here/mode" 2>/dev/null || echo ok)
    case "$mode" in
      ok) touch "$here/answered"; cat "$here/reply-sent.json" ;;
      lost) touch "$here/answered"; echo '{"error":{"code":"upstream","message":"the platform answered 504"}}'; exit 5 ;;
      refused) echo '{"error":{"code":"upstream","message":"the platform answered 504"}}'; exit 5 ;;
      denied) echo '{"error":{"code":"usage","message":"the reply is too long"}}'; exit 2 ;;
    esac ;;
  *) exit 2 ;;
esac
