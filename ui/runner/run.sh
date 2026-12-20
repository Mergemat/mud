#!/bin/sh
set -eu
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
exec "$here/../../scripts/apple-helper.sh" runner "$here/page.js" "$@"
