#!/bin/sh
# JSON on stdout: ask the user before a lockfile changes.
case "$(cat)" in
  *'"file_path":"'*'.lock"'*)
    printf '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"lockfiles change through the package manager"}}' ;;
esac
