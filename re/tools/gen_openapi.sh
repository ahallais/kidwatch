#!/bin/sh
# Regenerate endpoints_raw.txt, openapi.yaml/json and the offline Swagger page from the decompiled sources.
set -e
RE=$(cd "$(dirname "$0")/.." && pwd)
python3 -I "$RE/tools/endpoints.py" "$RE/src/sources" > "$RE/endpoints_raw.txt"
python3 -I "$RE/tools/gen_openapi.py" "$RE/src/sources" "$RE/endpoints_raw.txt" > "$RE/openapi.yaml"
python3 -I -c 'import sys,yaml,json; s=yaml.safe_load(open(sys.argv[1])); json.dump(s,open(sys.argv[2],"w"),indent=1,ensure_ascii=False); open(sys.argv[3],"w").write("window.SPEC = "+json.dumps(s,ensure_ascii=False)+";\n")' \
  "$RE/openapi.yaml" "$RE/openapi.json" "$RE/swagger/spec.js"
echo "$(grep -cE '^[a-z]' "$RE/endpoints_raw.txt") endpoints -> $RE/openapi.yaml"
