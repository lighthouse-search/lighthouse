#!/bin/sh
# Copy the extension into a writable location; index.py then points it at this
# crawl's site, server and token. The container's root FS is mounted read-only
# at runtime (see the crawler agent's `docker run`), so any mutation has to
# happen on the tmpfs.
set -eu

EXT_SRC=/app/extension-src
EXT_DST=${EXTENSION_DIR:-/tmp/extension}

rm -rf "$EXT_DST"
mkdir -p "$EXT_DST"
cp -r "$EXT_SRC"/. "$EXT_DST"/

export EXTENSION_DIR="$EXT_DST"
exec python /app/index.py
