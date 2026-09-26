#!/usr/bin/env bash
# Baixa as skins extras do Roundcube (Packagist/GitHub, versoes fixadas por commit)
# para ./roundcube/skins/ (montadas somente leitura pelo docker-compose.mail.yml).
# Rodar na VM, em /home/ronal/SafraCafe. Idempotente: refaz as pastas.
set -euo pipefail
DEST="${1:-/home/ronal/SafraCafe/roundcube/skins}"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
mkdir -p "$DEST"

dl() { # nome url
  curl -fsSL -o "$TMP/$1.zip" "$2"
  python3 - "$TMP/$1.zip" "$TMP/$1_x" <<'PY'
import sys, zipfile
zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])
PY
  rm -rf "$DEST/$1"
  mv "$TMP/$1_x"/* "$DEST/$1"
  echo "ok $1"
}

dl elastic2022      https://api.github.com/repos/seb1k/Elastic2022/zipball/780d591ebcd79cf65179495c7cd0af502c2ae90d
dl larry            https://api.github.com/repos/roundcube/larry/zipball/6a7c98a5285812a2f226fce6230d1f762386fb68
dl classic          https://api.github.com/repos/roundcube/classic/zipball/e6c39ab0d939e6b3bd46dde2a7519ea56d4ef76c
dl stretchedelastic https://api.github.com/repos/johndoh/roundcube-stretchedelastic/zipball/11362a26c76620509a5b0ee1c7fd804f7784dbd4
dl workbench        https://api.github.com/repos/AR-Sebastian/roundcube-skin-workbench/zipball/214dc54a1e13a39dcde813c611d4f375ed2bfe5d
