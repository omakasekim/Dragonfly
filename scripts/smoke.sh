#!/usr/bin/env bash
# Uses the `dragonfly` in PATH as the README describes the first minutes: without the network, in a throwaway home.
#
#   scripts/smoke.sh VERSION
set -euo pipefail
version=${1:?the version that it must have}
work=$(mktemp -d "${TMPDIR:-/tmp}/dragonfly-smoke.XXXXXX")
trap 'rm -rf -- "${work:?}"' EXIT
export DRAGONFLY_HOME="$work/data"
unset DRAGONFLY_COMTRADE_KEY
fail() {
    echo "smoke: $1" >&2
    exit 1
}
# Runs a command and wants this exit status of it. What it says goes into $work/said, without the lines on progress.
expect() {
    local wanted=$1 got=0
    shift
    "$@" >"$work/said" 2>"$work/progress" || got=$?
    [ "$got" = "$wanted" ] || { cat "$work/said" "$work/progress" >&2; fail "$* ended with $got, not $wanted"; }
}
said() {
    grep -q -- "$1" "$work/said" || { cat "$work/said" >&2; fail "it does not say: $1"; }
}
hashes() {
    (cd "$1" && find . -type f ! -name run.json -exec cksum {} + | sort)
}
[ "$(dragonfly --version)" = "dragonfly $version" ] || fail "it is $(dragonfly --version), not $version"
cd "$work"

expect 0 dragonfly doctor
said 'run dragonfly sync figaro'
expect 0 dragonfly report
said 'There is no run yet'

# The whole chain, and once more from the stored documents.
expect 0 dragonfly demo
id=shk_2025_islands
for f in BRIEF.md report.html numbers.json run.json; do
    [ -s "runs/$id/$f" ] || fail "the demo has not written $f"
done
expect 0 dragonfly replay "$id"
said 'Every step gives the same bytes again'
before=$(hashes "runs/$id")
expect 0 dragonfly report "$id"
[ "$before" = "$(hashes "runs/$id")" ] || fail "the brief of the same run is another one"

# A number that somebody has changed is noticed.
cp -R "runs/$id" "$work/changed"
step=$(find "$work/changed/steps" -name '*-demand.json')
sed 's/"central": -/"central": -9/' "$step" >"$work/step" && mv "$work/step" "$step"
expect 2 dragonfly replay "$work/changed"
grep -q 'no longer what this run wrote' "$work/progress" || fail "nobody notices that a result was changed"

# A measure is found in its notice, and followed by the id under which it was shown.
expect 0 dragonfly --made-up find 854231 --country TKL
said 'dragonfly run shk_2025_99001_tkl_1'
expect 0 dragonfly --made-up run shk_2025_99001_tkl_1
[ -s runs/shk_2025_99001_tkl_1/BRIEF.md ] || fail "a measure that was found cannot be run"

# An agent, here a small script, finds it too, and another one that only claims something gets nowhere.
cat >"$work/agent.sh" <<'EOF'
case $(cat) in
*'"paragraphs"'*) echo '{"paragraphs": ["The suppliers lose {{demand.total}} of output."], "further": []}' ;;
*'- o1: '*) echo '{"propose": "o1"}' ;;
*) echo '{"call": {"tool": "verify_policy_registry", "arguments": {"entity_or_hs_code": "854231", "registry": "federal_register", "country": "TKL"}}}' ;;
esac
EOF
cat >"$DRAGONFLY_HOME/agents.toml" <<EOF
[[agent]]
name = "finder"
command = ["/bin/sh", "$work/agent.sh"]

[[agent]]
name = "babbler"
command = ["/bin/echo", "I am sure that there is a duty of 100 %."]
EOF
expect 0 dragonfly --made-up investigate USA TKL --day 2025-06-24
grep -q 'What an agent makes of it' runs/shk_2025_99001_tkl_1*/BRIEF.md || fail "the words of the agent are not in the brief"
expect 1 dragonfly --made-up investigate USA TKL --day 2025-06-24 --agent babbler
said 'No official measure between the United States and Tokelau was proven'

# An agent of its own sees seven tools, and gets no shock accepted that nothing proves.
{
    printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}'
    printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/initialized"}'
    printf '%s\n' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
    printf '%s\n' '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"emit_policy_shock","arguments":{"shock_id":"shk_rumour","timestamp_utc":"2025-07-01T00:00:00Z","source_country":"USA","target_country":"TKL","channel":"economic_trade","instrument":"tariff","hs_codes":["854231"],"magnitude":{"type":"ad_valorem_pct","value":100},"confidence":1,"evidence_urls":[],"evidence":[]}}}'
} >"$work/asked"
expect 0 dragonfly --made-up mcp <"$work/asked"
[ "$(grep -o '"inputSchema"' "$work/said" | wc -l | tr -d ' ')" = 7 ] || fail "an agent does not see seven tools"
expect 0 dragonfly --made-up shock
if grep -q shk_rumour "$work/said"; then fail "a shock without evidence was accepted"; fi

# What is not stored is not known, and nobody is asked for it.
expect 2 dragonfly --offline corridor 854231 USA CHN 2025
[ ! -s "$work/said" ] || fail "there is an answer without a source"
echo "smoke: demo, find, run, replay, report and agents work, and what was changed or not proved is noticed"
