#!/bin/sh
# A stand-in `posts list` for the paging tests, named for the tool it is
# copied as. It lists the posts in `posts` beside it (`<id> <time>` a line,
# newest first) up to the end of --until's day, and logs each call in
# `calls`. As `meta` it keeps meta's rules: --limit is 1 to 100, there is no
# --cursor, and --until is a UTC day, included. With `fail-past-the-first`
# beside it, a list with --until fails.
here=$(dirname "$0")
name=$(basename "$0")
echo "$*" >> "$here/calls"
usage() { echo "{\"error\":{\"code\":\"usage\",\"message\":\"$1\"}}"; exit 2; }
case "$1 $2" in
  "info --json")
    echo "{\"schema\":\"cli-info/v1\",\"name\":\"$name\",\"version\":\"1.0.0\",\"profiles\":[\"social/v1\"]}"
    exit 0 ;;
  "posts list") shift 2 ;;
  *) usage "unknown command" ;;
esac
platform=$name limit=25 until=
while [ $# -gt 0 ]; do
  case "$1" in
    --json) shift ;;
    --platform) platform=$2; shift 2 ;;
    --limit) limit=$2; shift 2 ;;
    --until) until=$2; shift 2 ;;
    *) usage "unexpected argument $1" ;;
  esac
done
if [ "$name" = meta ] && { [ "$limit" -lt 1 ] || [ "$limit" -gt 100 ]; }; then
  usage "--limit is 1 to 100"
fi
if [ -n "$until" ] && [ -e "$here/fail-past-the-first" ]; then
  echo '{"error":{"code":"upstream","message":"the platform answered 504"}}'
  exit 5
fi
awk -v platform="$platform" -v limit="$limit" -v until="$until" '
  BEGIN { printf "{\"schema\":\"post-list/v1\",\"items\":[" }
  until != "" && substr($2, 1, 10) > until { next }
  n == limit { more = 1; exit }
  { printf "%s{\"platform\":\"%s\",\"id\":\"%s\",\"published_at\":\"%s\"}", (n++ ? "," : ""), platform, $1, $2 }
  END {
    printf "]"
    if (more) printf ",\"warnings\":[{\"code\":\"more-posts\",\"message\":\"more posts than --limit %s\"}]", limit
    print "}"
  }' "$here/posts"
