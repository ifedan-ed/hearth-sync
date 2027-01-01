#!/bin/bash
# tools/e2e/mac-hearth.sh HEARTH_CHECKOUT OUT - Hearth's server for macOS,
# for mac-run.sh alone (GitHub's Macs have no containers), built on any
# machine with Go. Hearth runs on Linux: what only
# Linux has is cut out of the checkout given, a throwaway one: the jail its
# document engines run in and the backup's idle priority, neither of which
# the run comes near.
set -euo pipefail
[ "$#" -eq 2 ] || { sed -n '2,8p' "$0" >&2; exit 2; }
mkdir -p "$2"
out=$(cd "$2" && pwd)
cd "$1"
# The server will not start without its web app's page; the run never opens
# it, so the page's unbuilt source (which has the markers the server fills
# in) stands in for the built app.
mkdir -p internal/web/dist
cp web/index.html internal/web/dist/index.html
rm internal/confined/jail_amd64.go internal/confined/jail_other.go
python3 -I - <<'PY'
import re
p = "internal/confined/jail.go"
s = open(p).read()
main = s.index("func JailMain(")
# With its comment: back to the blank line before it.
s = s[:s.rindex("\n\n", 0, main)] + "\n"
open(p, "w").write(s)
p = "internal/backup/restic/restic.go"
s = open(p).read()
s, n = re.subn(r"(?m)^.*(unix\.Gettid|unix\.Setpriority|unix\.SYS_IOPRIO_SET).*\n", "", s)
assert n == 3, n
open(p, "w").write(s)
PY
go run golang.org/x/tools/cmd/goimports@v0.38.0 -w internal/confined/jail.go internal/backup/restic/restic.go
for arch in arm64 amd64; do
  CGO_ENABLED=0 GOOS=darwin GOARCH=$arch go build -trimpath -o "$out/hearth-$arch" ./cmd/hearth
done
git rev-parse HEAD | tee "$out/hearth.commit"
