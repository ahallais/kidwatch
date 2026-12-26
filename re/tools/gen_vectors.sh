#!/bin/sh
# Regenerate kidwatch-api/tests/java_vectors.json from the Java reference.
set -e
D=$(cd "$(dirname "$0")" && pwd)
JAVA=${JAVA_HOME:-$HOME/.local/opt/jdk}/bin/java
"$JAVA" "$D/RefCrypto.java" > "$D/../../kidwatch-api/tests/java_vectors.json"
