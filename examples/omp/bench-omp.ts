// omp's own checks over the same calls as the bench (crates/akhook-examples/
// benches/omp.rs): its bash interceptor (src/tools/bash-interceptor.ts) on
// Bash calls, its TTSR manager (src/export/ttsr.ts) on Edit and Write calls,
// loaded from an omp checkout with what they import but do not use stubbed.
//
//   bun examples/omp/bench-omp.ts <oh-my-pi checkout, at v18.1.4>
//
// Prints the per-call p50/p99 of those checks alone: omp runs them in its
// own process, with no hook call around them. TTSR is timed once on the
// whole text; omp runs it on every delta the model streams.

import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"

const omp = process.argv[2]
if (!omp) throw new Error("usage: bun bench-omp.ts <oh-my-pi checkout>")
const agent = join(omp, "packages/coding-agent/src")

// The interceptor's rules, as omp's settings schema has them.
const schema = readFileSync(join(agent, "config/settings-schema.ts"), "utf8")
const literal = /export const DEFAULT_BASH_INTERCEPTOR_RULES: BashInterceptorRule\[\] = (\[[\s\S]*?\n\]);/.exec(schema)![1]

// ttsr.ts's imports of omp's native and utils packages become stubs: the
// bench does not install omp's dependencies.
const stubs = `
const AstMatchStrictness = {}; const astMatch = async () => ({ totalMatches: 0 });
const no = () => {}; const logger = { warn: no, debug: no, info: no, error: no };`

Bun.plugin({
  name: "omp stubs",
  setup(build) {
    const stub = (contents: string) => () => ({ contents, loader: "ts" as const })
    build.onLoad({ filter: /export\/ttsr\.ts$/ }, ({ path }) => ({
      contents: readFileSync(path, "utf8").replace(/^import .* from "@oh-my-pi\/pi-(natives|utils)";$/gm, "") + stubs,
      loader: "ts",
    }))
    build.onLoad({ filter: /config\/settings-schema\.ts$/ }, stub(`export const DEFAULT_BASH_INTERCEPTOR_RULES = ${literal}`))
    build.onLoad({ filter: /capability\/index\.ts$/ }, stub("export const defineCapability = (c) => c"))
  },
})

const { checkBashInterception } = await import(join(agent, "tools/bash-interceptor.ts"))
const { TtsrManager } = await import(join(agent, "export/ttsr.ts"))
const { parseRuleConditionAndScope } = await import(join(agent, "capability/rule.ts"))

// The built-in TTSR rules, as omp's builtin-defaults provider reads them.
const ttsr = new TtsrManager({ interruptMode: "never" })
const dir = join(agent, "discovery/builtin-rules")
for (const file of readdirSync(dir).filter((f) => f.endsWith(".md"))) {
  const [, front, body] = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/.exec(readFileSync(join(dir, file), "utf8"))!
  const frontmatter = Bun.YAML.parse(front) as Record<string, unknown>
  ttsr.addRule({ name: file.slice(0, -3), path: file, content: body, ...parseRuleConditionAndScope(frontmatter) })
}

// omp's tools, all there, so every interceptor rule applies.
const tools = ["read", "grep", "glob", "edit", "write", "hub"]

const cases = join(import.meta.dir, "cases")
const calls = readdirSync(cases)
  .sort()
  .map((f) => JSON.parse(readFileSync(join(cases, f), "utf8")))
  .filter((c) => c.hook === "PreToolUse")
  .map(({ input: { tool_name: name, tool_input: input } }) =>
    name === "Bash"
      ? () => checkBashInterception(input.command, tools).block
      : () =>
          ttsr.checkSnapshot(input.new_string ?? input.content ?? "", {
            source: "tool",
            toolName: name === "Write" ? "write" : "edit",
            filePaths: [input.file_path],
            streamKey: "toolcall:1",
          }).length > 0,
  )

const held = calls.filter((call) => call()).length
for (let i = 0; i < 200; i++) for (const call of calls) call()
const times: number[] = []
const until = performance.now() + Number(process.env.AKHOOK_BENCH_SECS ?? 2) * 1000
while (performance.now() < until) {
  for (const call of calls) {
    const start = performance.now()
    call()
    times.push(performance.now() - start)
  }
}
times.sort((a, b) => a - b)
const at = (q: number) => (times[Math.floor((times.length - 1) * q)] * 1000).toFixed(1)
const mean = ((times.reduce((a, b) => a + b, 0) / times.length) * 1000).toFixed(1)
console.log(`| omp (bun ${Bun.version}) | 37 | — | ${held}/${calls.length} | ${at(0.5)} | ${at(0.99)} | ${mean} |`)
