#!/bin/sh
# Exit code 2 refuses the call, with stderr as the reason.
case "$(cat)" in
  *'rm -rf /"'* | *'rm -rf / '*) echo "refusing to remove the root directory" >&2; exit 2 ;;
esac
