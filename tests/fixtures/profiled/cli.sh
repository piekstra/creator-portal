#!/bin/sh
# A stand-in for a tool that requires `--profile <NAME>` on every command but
# `info`, as pk-cli-config 0.50 words it. The profiles are the files named
# `tool-<name>` beside it: a call is logged in `calls` as it came, then
# handed to its profile's file without the flag.
here=$(dirname "$0")
echo "$*" >> "$here/calls"
usage() {
  echo "{\"error\":{\"code\":\"usage\",\"message\":\"$1\",\"remedy\":\"$2\"}}"
  exit 2
}
name= rest= n=$#
while [ $n -gt 0 ]; do
  a=$1; shift; n=$((n - 1))
  if [ -z "$rest" ] && [ "$a" = --profile ]; then
    name=$1; shift; n=$((n - 1)); continue
  fi
  [ "$a" = -- ] && rest=1
  set -- "$@" "$a"
done
if [ "$1" = info ]; then
  echo '{"schema":"cli-info/v1","name":"fake","version":"2.0.0","profiles":["social/v1"]}'
  exit 0
fi
[ -n "$name" ] || usage "this command acts on an account and needs \`--profile <NAME>\`; there is no default profile; profiles: home, work" "pass one, e.g. \`fake --profile <NAME> …\`"
[ -f "$here/tool-$name" ] || usage "no profile \`$name\`; configured: home, work" "add it with \`fake profiles add $name\`"
exec /bin/sh "$here/tool-$name" "$@"
