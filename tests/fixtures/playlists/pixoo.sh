#!/bin/sh
# A stand-in Pixoo tool for the playlist tests: the account's lists, and
# tunes. Every call is logged beside it in `calls`.
here=$(dirname "$0")
echo "$*" >> "$here/calls"
case "$1 $2" in
  "playlist list")
    echo '{"schema":"pixoo-playlist-list/v1","playlists":[{"play_id":7001,"name":"Example Evenings","description":"","hidden":false,"count":2,"cover_file_id":null},{"play_id":7002,"name":"Example Coasts","description":"","hidden":true,"count":1,"cover_file_id":null}],"truncated":false}' ;;
  "playlist show")
    case "$3" in
      7001) echo '{"schema":"pixoo-playlist/v1","play_id":7001,"name":"Example Evenings","description":"","hidden":false,"count":2,"items":[{"gallery_id":900001,"title":"Example Lantern","file_id":"group1/M00/00/00/dummy1","author":"Example Studio","own":true,"private":false},{"gallery_id":900050,"title":"Example Elsewhere","file_id":"group1/M00/00/00/dummy50","author":"Follower A","own":false,"private":false}],"truncated":false}' ;;
      7002) echo '{"schema":"pixoo-playlist/v1","play_id":7002,"name":"Example Coasts","description":"","hidden":true,"count":1,"items":[{"gallery_id":900002,"title":"Snowy Harbour","file_id":"group1/M00/00/00/dummy2","author":"Example Studio","own":true,"private":false}],"truncated":false}' ;;
      *) echo '{"error":{"code":"not_found","message":"no such playlist"}}'; exit 4 ;;
    esac ;;
  "tune render")
    out=""; id=""
    while [ $# -gt 0 ]; do
      case "$1" in
        --output) out="$2"; shift ;;
        --) id="$2"; break ;;
      esac
      shift
    done
    [ "$id" = broken-tune ] && { printf 'RIFF' > "$out"; echo '{"error":{"code":"failed","message":"the render stopped"}}'; exit 1; }
    [ "$id" = example-tune ] || { echo '{"error":{"code":"not_found","message":"no tune named that"}}'; exit 4; }
    printf 'RIFF\044\000\000\000WAVEexample' > "$out"
    echo '{"schema":"pixoo-tune-render/v1"}' ;;
  *) exit 2 ;;
esac
