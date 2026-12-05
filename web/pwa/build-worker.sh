#!/bin/sh
set -eu
worker_source="$PWD/pwa/worker.js"
cd "$TRUNK_STAGING_DIR"

# Pin the offline page to its own JS, CSS and Wasm during rolling deploys.
revision=$(cksum < index.html | awk '{print $1}')
page="offline-$revision.html"
cp index.html "$page"
{
    printf 'const offlinePage = "/%s";\n' "$page"
    printf 'const assets = [\n'
    for asset in overpip-web-*.js overpip-web-*_bg.wasm style-*.css favicon.ico assets/favicon.svg assets/action-icons.svg assets/apple-touch-icon.png assets/manifest.webmanifest assets/icon-*.png; do
        test -s "$asset"
        printf '  "/%s",\n' "$asset"
    done
    printf '];\n'
    cat "$worker_source"
} > sw.js
