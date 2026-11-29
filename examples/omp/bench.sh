#!/usr/bin/env bash
# Every bench of omp's rules, release builds, from the repository's root:
#
#   nix shell nixpkgs#hyperfine nixpkgs#bun nixpkgs#jq -c nix develop -c examples/omp/bench.sh
#
# 1. in process, Host::hook per call (crates/akhook-examples/benches/omp.rs);
# 2. the steps of an `akhook ... hook` process (crates/akhook-cli/benches/cli.rs);
# 3. the process, cold and warm, with hyperfine;
# 4. omp's own checks with bun (bench-omp.ts), on a checkout of omp v18.1.4
#    in $OMP_SRC (cloned there when missing; ~/.cache/akhook-bench/oh-my-pi
#    by default).
#
# AKHOOK_BENCH_SECS sets how long each in-process config runs (2 s).
set -euo pipefail
cd "$(dirname "$0")/../.."
example=$PWD/examples/omp

echo "## Machine"
echo
echo "$(lscpu | sed -n 's/^Model name: *//p'), $(nproc) threads, $(free -g | awk '/^Mem:/ {print $2}') GiB, $(uname -sr)"
echo

echo "## In process"
echo
cargo bench -q -p akhook-examples --bench omp
echo

echo "## An akhook process, step by step"
echo
cargo bench -q -p akhook-cli --bench cli
echo

echo "## An akhook process, whole"
echo
cargo build -q --release -p akhook-cli
akhook=$PWD/target/release/akhook
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
call() { # case file, cwd → stdin
  jq -c --arg cwd "$2" '.input | .cwd = $cwd' "$example/cases/$1"
}
call 14-bash-plain.json "$example" >"$work/miss.json"
call 01-bash-cat.json "$example" >"$work/hit.json"
call 14-bash-plain.json / >"$work/none.json"
hook="$akhook claude-code hook PreToolUse"
XDG_STATE_HOME=$work/warm $hook --config "$example/akhook.config.js" <"$work/miss.json" >/dev/null
# One hyperfine run a call: it takes one stdin a run.
run() { # name, stdin, command...
  local name=$1 input=$2
  shift 2
  hyperfine -N --warmup 3 --runs 50 --style none --export-json "$work/one.json" \
    -n "$name" --input "$input" "$@" >/dev/null
  jq -r '.results[0] | .summary as $s
    | [$s.time_wall_clock | .median, .mean, .min, .max] + [$s.time_cpu.median]
    | "| '"$name"' | \(map(. * 10000 | round / 10 | tostring) | join(" | ")) |"' "$work/one.json"
}
state="env XDG_STATE_HOME=$work/warm"
echo "| call | median ms | mean ms | min ms | max ms | CPU ms, median |"
echo "|---|---|---|---|---|---|"
run "no config: process start, read the call, look for a config" "$work/none.json" "$hook"
run "cold: a new database, the example, no rule holds" "$work/miss.json" \
  --prepare "rm -rf $work/cold" "env XDG_STATE_HOME=$work/cold $hook"
run "warm: the example, no rule holds" "$work/miss.json" "$state $hook"
run "warm: the example, a rule denies" "$work/hit.json" "$state $hook"
run "warm: fixed rules (37), no rule holds" "$work/miss.json" "$state $hook --config $example/bench/fixed-37.config.js"
echo

echo "## omp's own checks"
echo
omp=${OMP_SRC:-$HOME/.cache/akhook-bench/oh-my-pi}
if [ ! -d "$omp" ]; then
  git clone -q --depth 1 --branch v18.1.4 https://github.com/can1357/oh-my-pi "$omp"
fi
echo "| config | rules | load ms | calls held | p50 µs | p99 µs | mean µs |"
echo "|---|---|---|---|---|---|---|"
bun "$example/bench-omp.ts" "$omp"
