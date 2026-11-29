# OpenCode, headless, against the scripted model, with the opencode-guard
# example's rules: one `opencode run` per behaviour, each checked through
# what the model was sent.
. /e2e/lib.sh
model
project
akhook init opencode
printf 'echo installed > /tmp/installed\n' > /work/install.sh
cat > /work/opencode.json <<JSON
{
  "provider": {
    "emulate": {
      "npm": "@ai-sdk/openai-compatible",
      "name": "emulate",
      "options": { "baseURL": "$MODEL/v1", "apiKey": "e2e" },
      "models": { "e2e": { "name": "e2e", "tool_call": true } }
    }
  },
  "model": "emulate/e2e"
}
JSON
run() { timeout 300 opencode run --standalone "$@"; }

# tool.before deny: the force-push fails with the reason. session.before
# context goes to the model with the session's requests.
run --auto "push the branch"
sent "akhook [no-force-push]: check the remote branch before force-pushing"
not_pushed
sent "this repo builds with \`cargo\`; run \`cargo test\` before you finish"

# turn.before context reaches the model; tool.after context on a failed call
# is added to the error the model gets (in a JSON string, in emulate's JSON).
run --auto "deploy the build"
sent "deploys follow the release checklist in docs/release.md"
sent 'File not found: /work/NOTES.md\\n\\nthat file is not there: list the directory before reading another'

# turn.before deny: the prompt never reaches the model. OpenCode lets no
# session hook fail, so the run fails with a server error; the reason is in
# OpenCode's log.
if run --auto "clean up the production database"; then
  echo "fail: the denied prompt ran" >&2
  exit 1
fi
not_sent "clean up the production database"
if grep -qF "akhook [no-production]: the production database is off limits to agents" /root/.local/share/opencode/log/*.log; then
  echo "ok: OpenCode logged the reason"
else
  echo "fail: OpenCode's log has no reason" >&2
  exit 1
fi

# tool.before ask: akhook's permission prompt. Headless, OpenCode rejects
# it, and the call fails; with --auto it approves it, and the call runs.
run "install the tool" 2>&1 | tee /tmp/declined.log
if grep -qF "permission requested: akhook (shell)" /tmp/declined.log; then
  echo "ok: OpenCode asked under akhook"
else
  echo "fail: OpenCode never asked" >&2
  exit 1
fi
sent "This non-interactive run cannot ask the user for permission, so the request was rejected."
if [ -e /tmp/installed ]; then
  echo "fail: the declined call ran" >&2
  exit 1
fi
run --auto "install the tool"
if [ -e /tmp/installed ]; then
  echo "ok: the approved call ran"
else
  echo "fail: the approved call never ran" >&2
  exit 1
fi

# turn.after deny, on the agent's last message (turn.message): each run's
# "done" keeps the session going with the reason; so does the first run's
# "one test fails", though the session went on before; "the tests pass"
# lets every run end.
sent "akhook [tests-before-idle]: run \`cargo test\` and say whether the tests pass"
sent "ran cargo test; one test fails"
