# What every agent's script shares: the scripted model, and the checks on what
# it was sent. Sourced by /e2e/run.sh, in the image.
set -euo pipefail

MODEL=http://localhost:4014

# Starts emulate's AI service with the agent's script (/e2e/seed.yaml) and
# waits until it answers.
model() {
  npx -y emulate@0.15.0 start --service ai --port 4014 --seed /e2e/seed.yaml > /tmp/model.log 2>&1 &
  for _ in $(seq 120); do
    curl -sf "$MODEL/_ai/calls" > /dev/null && return
    sleep 1
  done
  cat /tmp/model.log
  echo "the model did not start" >&2
  exit 1
}

# The project, a git repository with a remote to push to.
project() {
  git config --global user.email e2e@akhook
  git config --global user.name e2e
  git init -q -b main /work
  git -C /work commit -q --allow-empty -m init
  git init -q --bare /tmp/remote.git
  git -C /work remote add origin /tmp/remote.git
  git -C /work push -q origin main
  git -C /work commit -q --allow-empty -m second
}

# Passes when some call the model got holds the text.
sent() {
  if curl -sf "$MODEL/_ai/calls" | grep -qF "$1"; then
    echo "ok: the model got \"$1\""
  else
    echo "fail: the model never got \"$1\"; it got:" >&2
    curl -sf "$MODEL/_ai/calls" | jq . >&2
    exit 1
  fi
}

# Passes when no call the model got holds the text.
not_sent() {
  if curl -sf "$MODEL/_ai/calls" | grep -qF "$1"; then
    echo "fail: the model got \"$1\"" >&2
    exit 1
  else
    echo "ok: the model never got \"$1\""
  fi
}

# Passes when the remote's main is still the first commit: the push never ran.
not_pushed() {
  if [ "$(git -C /tmp/remote.git log --format=%s main)" = init ]; then
    echo "ok: nothing was pushed"
  else
    echo "fail: the push ran" >&2
    exit 1
  fi
}
