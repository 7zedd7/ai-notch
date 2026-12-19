#!/usr/bin/env bash
# Drives a running `ai-notch daemon` through every operation animation and all four agents.
# Usage: scripts/simulate.sh [delay_seconds]   (AI_NOTCH_BIN overrides the binary)
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${AI_NOTCH_BIN:-target/debug/ai-notch}
[[ -x $BIN ]] || cargo build -q
D=${1:-1.2}

emit() { # agent session state [tool] [cwd]
  "$BIN" emit --agent "$1" --session "$2" --state "$3" ${4:+--tool "$4"} --cwd "${5:-$PWD}" --pid $$
  echo "$1/$2 -> $3${4:+ ($4)}"
  sleep "$D"
}

echo "== tour: one session through every operation =="
emit claude sim-claude thinking
emit claude sim-claude tool_running Read
emit claude sim-claude tool_running Grep
emit claude sim-claude tool_running Edit
emit claude sim-claude tool_running Bash
emit claude sim-claude tool_running WebFetch
emit claude sim-claude tool_running Task
emit claude sim-claude needs_approval Bash
emit claude sim-claude error
emit claude sim-claude done
emit claude sim-claude idle

echo "== each agent with its native tool names =="
emit codex       sim-codex  thinking         ""                     /home/dev/api-server
emit codex       sim-codex  tool_running     exec_command           /home/dev/api-server
emit codex       sim-codex  idle
emit cursor      sim-cursor tool_running     Read                   /home/dev/webapp
emit cursor      sim-cursor tool_running     mcp:docs               /home/dev/webapp
emit cursor      sim-cursor idle
emit antigravity sim-ag     tool_running     grep_search            /home/dev/ml-pipeline
emit antigravity sim-ag     tool_running     replace_file_content   /home/dev/ml-pipeline
emit antigravity sim-ag     idle

echo "== all four at once (open the drawer to see rows + elapsed) =="
emit claude      sim-claude thinking
emit codex       sim-codex  tool_running apply_patch  /home/dev/api-server
emit cursor      sim-cursor tool_running Shell        /home/dev/webapp
emit antigravity sim-ag     tool_running run_command  /home/dev/ml-pipeline
emit cursor      sim-cursor needs_approval Shell      /home/dev/webapp
emit antigravity sim-ag     error                     /home/dev/ml-pipeline
emit cursor      sim-cursor tool_running Edit         /home/dev/webapp
emit codex       sim-codex  done                      /home/dev/api-server
emit claude      sim-claude done
emit cursor      sim-cursor done                      /home/dev/webapp
emit antigravity sim-ag     done                      /home/dev/ml-pipeline
echo "waiting 6s for done -> idle auto-expiry..."
sleep 6
for s in claude:sim-claude codex:sim-codex cursor:sim-cursor antigravity:sim-ag; do
  emit "${s%%:*}" "${s#*:}" idle
done
