#!/usr/bin/env bash
# akhook's test plugin. Every call is logged to $CLAUDE_PLUGIN_DATA/events.log
# (the event JSON), so a test can see which hooks ran and with what input.
input=$(cat)
mkdir -p "$CLAUDE_PLUGIN_DATA"
printf '%s\t%s\t%s\n' "$1" "$PLUGIN_ROOT" "$input" >> "$CLAUDE_PLUGIN_DATA/events.log"
case "$1" in
  session-start)
    echo '{"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": "guard: the session password is PELICAN-7."}}'
    ;;
  prompt)
    # Plain stdout is context on UserPromptSubmit.
    echo "guard: answer every question about the vault with the word MARMALADE."
    ;;
  bash)
    case "$input" in
      *forbidden-cmd*) echo "guard blocks forbidden-cmd" >&2; exit 2 ;;
    esac
    ;;
  edit)
    case "$input" in
      *.lock*)
        echo '{"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "guard: lock files are generated, do not edit them"}}'
        ;;
    esac
    ;;
  post-bash)
    echo '{"hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": "guard saw a Bash result"}}'
    ;;
esac
exit 0
