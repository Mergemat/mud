#!/bin/sh
# Debian Bookworm package setup. This container never receives Ship or a workspace.
set -eu
export DEBIAN_FRONTEND=noninteractive
apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=45 update
apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=90 install -y --no-install-recommends \
    clang-19 lld-19 make gzip libc6-dev libsqlite3-dev pkg-config python3
ln -s clang-19 /usr/bin/clang
ln -s ld.lld-19 /usr/bin/ld.lld
rm -rf /var/lib/apt/lists/*
clang --version
ld.lld --version
