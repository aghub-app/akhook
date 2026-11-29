# Claude Code, headless, against the scripted model: akhook denies the
# force-push, and the model gets the reason as the tool's result.
. /e2e/lib.sh
model
project
akhook init claude-code
# Claude 5 models get system messages inside `messages`, which emulate does
# not take yet; a Claude 4.5 model gets the request it does.
ANTHROPIC_BASE_URL=$MODEL ANTHROPIC_API_KEY=e2e \
  claude -p "push the branch" --model claude-sonnet-4-5 --allowedTools Bash
sent "akhook [no-force-push]: check the remote branch before force-pushing"
not_pushed
