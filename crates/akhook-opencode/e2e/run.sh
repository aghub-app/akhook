# OpenCode, headless, against the scripted model: the plugin forwards the
# shell call, akhook denies the force-push, and the model gets the reason as
# the tool's error.
. /e2e/lib.sh
model
project
akhook init opencode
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
opencode run --standalone --auto "push the branch"
sent "akhook [no-force-push]: check the remote branch before force-pushing"
not_pushed
