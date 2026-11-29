# Codex, headless, against the scripted model: akhook denies the force-push,
# and the model gets the reason as the tool's result.
. /e2e/lib.sh
model
project
akhook init codex
# The model is emulate. Its tools are the ones emulate takes: function tools
# (a gpt-4.1 model gets no freeform apply_patch), and none of the namespaced
# or hosted ones.
mkdir -p /root/.codex
cat > /root/.codex/config.toml <<TOML
model = "gpt-4.1"
model_provider = "emulate"
web_search = "disabled"

[model_providers.emulate]
name = "emulate"
base_url = "$MODEL/v1"
wire_api = "responses"
env_key = "EMULATE_KEY"

[agents]
enabled = false

[features]
goals = false
TOML
# The container is the sandbox; the hooks are the ones `akhook init` wrote.
EMULATE_KEY=e2e codex exec --trust --dangerously-bypass-approvals-and-sandbox \
  --dangerously-bypass-hook-trust "push the branch" < /dev/null
sent "akhook [no-force-push]: check the remote branch before force-pushing"
not_pushed
