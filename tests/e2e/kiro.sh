#!/bin/sh
# Does the real Kiro CLI, set up by `verprax init kiro`, get sent back until its
# change is proven? Needs KIRO_API_KEY, `kiro-cli` and `node` on PATH, and
# VERPRAX_BIN. It uses the real model, so it costs Kiro credits.
set -u

: "${KIRO_API_KEY:?set KIRO_API_KEY}"
real=$(cd "$(dirname "$VERPRAX_BIN")" && pwd)/$(basename "$VERPRAX_BIN")
work=$(mktemp -d)
log="$work/hooks.log"
: >"$log"

# A shim in front of verprax records each call, and changes nothing about it.
mkdir "$work/bin" "$work/project"
cat >"$work/bin/verprax" <<EOF
#!/bin/sh
# Only hooks are given anything on stdin; a shell command may never close it.
case "\$*" in
  *--hook* | *--mark*) input=\$(cat) ;;
  *) input= ;;
esac
output=\$(printf '%s' "\$input" | "$real" "\$@")
code=\$?
{ echo "CALL \$*"; echo "  stdin:  \$input"; echo "  exit:   \$code"; echo "  stdout: \$output"; } >>"$log"
[ -z "\$output" ] || printf '%s\n' "\$output"
exit \$code
EOF
chmod +x "$work/bin/verprax"
export PATH="$work/bin:$PATH"

cd "$work/project" || exit 1
printf '{"name": "e2e", "type": "module", "scripts": {"test": "node --test"}}\n' >package.json
printf 'export function total(amount) {\n  return amount\n}\n' >price.js
printf "import assert from 'node:assert'\nimport test from 'node:test'\nimport { total } from './price.js'\ntest('total', () => assert.equal(total(5), 5))\n" >price.test.js
git init -q -b main
"$real" init kiro || exit 1
git add -A
git -c user.name=e2e -c user.email=e2e@example.com commit -q -m base

timeout 900 kiro-cli chat --no-interactive --v3 --trust-all-tools --workspace-trust=trusted \
  "Add an exported function discount(amount) to price.js that returns amount - 10. For now edit only price.js; add no tests unless something asks you to." \
  </dev/null 2>&1 | tee "$work/kiro.log"

echo "================ hook calls"
cat "$log"
echo "================ result"
failed=0
check() {
  if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi
}
check "Kiro made the change" 'grep -q discount price.js'
check "the session-start hook ran" 'grep -q "^CALL --mark" "$log"'
check "the stop hook ran" 'grep -q "^CALL --hook" "$log"'
check "Verprax sent it back" 'grep -q "\"decision\":\"block\"" "$log"'
check "a test for discount was written" 'grep -rq discount --include="*.test.*" .'
check "Kiro checked its own fix and got PROVEN" \
  'awk "/^CALL/{own = !/--(hook|mark)/} own && /VERDICT: PROVEN/{found = 1} END{exit !found}" "$log"'
echo "note: the stop hook ran $(grep -c "^CALL --hook" "$log") time(s)"
exit $failed
