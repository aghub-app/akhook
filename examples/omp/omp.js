// omp's built-in rules (oh-my-pi v18.1.4, packages/coding-agent), as data.
// akhook.config.js turns them into rules; the bench (crates/akhook-examples/
// benches/omp.rs) builds its configs from the same data. Paths below are
// in omp's source.

import { all, any, glob, matcher, not, regex } from "akhook/when"

// omp checks a command as a whole and as each of its segments, minus the
// segments that read a pipe (`ls | grep x` is fine) and minus leading
// NAME=value assignments; its patterns start with `^\s*`. Here a pattern
// starts where a command may start: at the start of the script, or after
// `;`, a newline, `&&`, `||` or a lone `&`, but not after a lone `|`.
// Unlike omp's scanner this does not see quotes: `echo "a; cat b"` holds.
export const START = String.raw`(?:^|[;\n]|&&|\|\||[^|>&<]&)\s*(?:[A-Za-z_][A-Za-z0-9_]*=\S*\s+)*`

// src/config/settings-schema.ts, DEFAULT_BASH_INTERCEPTOR_RULES, checked in
// src/tools/bash-interceptor.ts (bashInterceptor.enabled, off by default).
// Messages name Claude Code's tools instead of omp's; omp's `hub` tool is
// Bash with run_in_background.
export const interceptor = [
  {
    id: "bash-read",
    patterns: [START + String.raw`(?:cat|head|tail|less|more)\s+`],
    message: "Use the Read tool instead of cat/head/tail. It provides better context and handles binary files.",
  },
  {
    id: "bash-grep",
    patterns: [START + String.raw`(?:grep|rg|ripgrep|ag|ack)\s+`],
    message: "Use the Grep tool instead of grep/rg. It respects .gitignore and provides structured output.",
  },
  {
    id: "bash-find",
    patterns: [START + String.raw`(?:find|fd|locate)\s+.*(?:-name|-iname|-type|--type|-glob)`],
    message: "Use the Glob tool instead of find/fd. It respects .gitignore and is faster for glob patterns.",
  },
  {
    id: "bash-sed-i",
    patterns: [START + String.raw`sed\s+(?:-i|--in-place)`],
    message: "Use the Edit tool instead of sed -i. It provides diff preview and fuzzy matching.",
  },
  {
    id: "bash-perl-i",
    patterns: [START + String.raw`perl\s+.*-[pn]?i`],
    message: "Use the Edit tool instead of perl -i. It provides diff preview and fuzzy matching.",
  },
  {
    id: "bash-awk-inplace",
    patterns: [START + String.raw`awk\s+.*-i\s+inplace`],
    message: "Use the Edit tool instead of awk -i inplace. It provides diff preview and fuzzy matching.",
  },
  {
    id: "bash-background",
    // omp: `^\s*nohup\s+|(?<!&)\&\s*$`; Rust's regex has no look-behind.
    patterns: [START + String.raw`nohup\s+`, String.raw`(?:^|[^&])&\s*$`],
    message: "Use Bash with run_in_background instead of nohup or background shell syntax so the process stays observable and managed.",
  },
  {
    id: "bash-service",
    // omp: `docker\s+compose\s+up(?!.*(?:\s-d(?:\s|$)|--detach))`; the
    // look-ahead becomes `unless`.
    patterns: [
      START +
        String.raw`(?:(?:bun|npm|pnpm|yarn)\s+(?:run\s+)?(?:dev|start)(?:\s|$)|(?:vite|next\s+dev|nuxt\s+dev|nodemon|lldb|gdb|tail\s+-f)(?:\s|$)|docker\s+compose\s+up(?:\s|$))`,
    ],
    unless: String.raw`docker\s+compose\s+up.*(?:\s-d(?:\s|$)|--detach)`,
    message: "Use Bash with run_in_background for services, watchers, and debuggers so they can be observed and controlled.",
  },
  {
    id: "bash-watch",
    patterns: [
      START +
        String.raw`(?:(?:bun|npm|pnpm|yarn)\s+(?:run\s+)?\S+|cargo\s+watch|watchexec|pytest|vitest|jest|tsc)[\s\S]*(?:--watch|-w)(?:\s|$)`,
    ],
    message: "Use Bash with run_in_background for watch mode so its output, input, and lifecycle stay managed.",
  },
]

// The interceptor's echo/printf redirect rule needs look-behind and
// look-ahead (a redirect into a real file, not /dev/null and the like), which
// Rust's regex does not have: it stays a JS regex, in a matcher.
const DEVICE = String.raw`(?:"/dev/(?:null|tty|stdout|stderr)"|'/dev/(?:null|tty|stdout|stderr)'|/dev/(?:null|tty|stdout|stderr))`
export const redirect = {
  id: "bash-write",
  pattern:
    START +
    String.raw`(echo|printf|cat\s*<<)\s+(?:(?:[^"'>]|"[^"]*"|'[^']*')|(?<!\|)>{1,2}\|?\s*${DEVICE}(?:[\s;&|]|$))*(?<!\|)>{1,2}\|?\s*(?!${DEVICE}(?:[\s;&|]|$))[$\w./~"'-]`,
  message: "Use the Write tool instead of echo/cat redirection. It handles encoding and provides confirmation.",
}

// A regex test run by JS's own engine, for what Rust's regex cannot read.
// `(?ims)` in front becomes flags, as omp's compileRuleCondition does.
const compiled = new Map()
export const jsRegex = matcher("js_regex", (text, source) => {
  let re = compiled.get(source)
  if (!re) {
    const [, flags = "", body] = /^(?:\(\?([ims]+)\))?([\s\S]*)$/.exec(source)
    re = new RegExp(body, flags)
    compiled.set(source, re)
  }
  return typeof text === "string" && re.test(text)
})

// src/discovery/builtin-rules/*.md (ttsr.builtinRules, on by default): a
// regex over what an edit or write streams, scoped to file globs. All ship
// with `interruptMode: never`: the call runs and the rule's text reaches the
// model with its result. `ast` rules are ast-grep patterns in omp; here they
// are regexes that approximate them.
const ts = ["**/*.ts", "**/*.tsx"]
const tsAll = ["**/*.{ts,tsx,mts,cts}"]
const go = ["**/*.go"]
const rs = ["**/*.rs"]
export const ttsr = [
  { id: "go-add-cleanup", globs: go, patterns: [String.raw`runtime\.SetFinalizer`],
    text: "Prefer runtime.AddCleanup over runtime.SetFinalizer for new code (Go 1.24)" },
  { id: "go-bench-loop", globs: ["**/*_test.go"], ast: true,
    patterns: [String.raw`for\s+\w+\s*:=\s*0\s*;\s*\w+\s*<\s*\w+\.N\s*;\s*\w+\+\+`],
    text: "Use for b.Loop() in benchmarks instead of the for i := 0; i < b.N; i++ loop (Go 1.24)" },
  { id: "go-exp-promoted", globs: go, patterns: [String.raw`"golang\.org/x/exp/slices"`, String.raw`"golang\.org/x/exp/maps"`],
    text: "Use the standard library slices and maps packages instead of golang.org/x/exp/{slices,maps}" },
  { id: "go-ioutil", globs: go, patterns: [String.raw`"io/ioutil"`],
    text: "Use io and os instead of the deprecated io/ioutil package" },
  { id: "go-join-hostport", globs: go, patterns: [String.raw`fmt\.Sprintf\("%s:%d"`],
    text: 'Build network addresses with net.JoinHostPort, not fmt.Sprintf("%s:%d", host, port) — the Sprintf form breaks on IPv6' },
  { id: "go-new-expr", globs: go, ast: true,
    patterns: [String.raw`func\s+\w+\s*(?:\[[^\]]*\])?\(\s*\w+\s+\w+\s*\)\s*\*\w+\s*\{\s*return\s+&\w+\s*\}`],
    text: "Use new(expr) for pointer-to-value helpers instead of `func ptr[T any](v T) *T { return &v }` (Go 1.26)" },
  { id: "go-rand-v2", globs: go, patterns: [String.raw`"math/rand"`],
    text: "Prefer math/rand/v2 over the legacy math/rand package" },
  { id: "go-range-int", globs: go, ast: true,
    patterns: [String.raw`for\s+\w+\s*:=\s*0\s*;\s*\w+\s*<\s*[^;{]+;\s*\w+\+\+\s*\{`],
    text: "Use for i := range n instead of the C-style for i := 0; i < n; i++ loop (Go 1.22)" },
  { id: "rs-box-leak", globs: rs, patterns: [String.raw`Box::leak`],
    text: "Never use Box::leak - it intentionally leaks memory" },
  { id: "rs-future-prelude", globs: rs, patterns: [String.raw`std::future::Future`],
    text: "Use Future not std::future::Future - it's in the prelude" },
  { id: "rs-lazylock", globs: rs, patterns: [String.raw`once_cell::`, String.raw`OnceLock::new`],
    text: "Prefer std::sync::LazyLock over OnceLock and once_cell" },
  { id: "rs-match-ergonomics", globs: rs, patterns: [String.raw`\(ref mut `, String.raw`\(ref [a-z_]`],
    text: "Use match ergonomics instead of ref/ref mut patterns" },
  { id: "rs-parking-lot", globs: rs,
    patterns: [String.raw`\.lock\(\)\.unwrap\(\)`, String.raw`\.read\(\)\.unwrap\(\)`, String.raw`\.write\(\)\.unwrap\(\)`],
    text: "Use parking_lot instead of std::sync for Mutex/RwLock" },
  { id: "rs-result-type", globs: rs, patterns: [String.raw`type\s+Result<[A-Za-z_]\w*>\s*=`],
    text: "Result type aliases must include a defaulted error type parameter" },
  { id: "ts-bare-catch", globs: ts, patterns: [String.raw`catch \(_`],
    text: "Use bare `catch {` when the error binding is unused" },
  { id: "ts-import-type", globs: ts, patterns: [String.raw`import\(`],
    text: "Use `import type`, not `import('pkg').Type` in type positions" },
  { id: "ts-no-any", globs: ts, patterns: [String.raw`: any|as any`],
    text: "Never use `any` in TypeScript annotations or assertions — use `unknown`, generics, a schema parse at trust boundaries, or the actual type" },
  { id: "ts-no-deprecated-leftovers", globs: ts, patterns: [String.raw`@deprecated`],
    text: "Do not leave `@deprecated` shims behind after refactors — update call sites and remove the old API" },
  { id: "ts-no-dynamic-import", globs: ts, patterns: [String.raw`await import\(`],
    text: "Do not use `await import()` — use static imports unless dynamic loading is unavoidable" },
  { id: "ts-no-inline-cast-access", globs: tsAll, ast: true,
    patterns: [String.raw`\([^()]*\bas\s*\{[^{}]*\}\s*\)\s*(?:\?\.|\.|\[)`],
    text: "Don't assert an inline object type and immediately read a property — `(x as { y: T }).y` trusts an unchecked shape; validate with a schema parse at trust boundaries, narrow with `in`/`typeof`, or use a validated named type" },
  { id: "ts-no-local-is-record", globs: tsAll,
    patterns: [
      String.raw`\bfunction\s+isRecord(?:\s*<[^>]*>)?\s*\(`,
      String.raw`\b(?:const|let|var)\s+isRecord\b\s*(?::[\s\S]{0,300}?)?=\s*(?:async\s+)?(?:function\b|(?:<[^>\n]*>\s*)?(?:\([^)]*\)|[A-Za-z_$][\w$]*)\s*(?::[\s\S]{0,300}?)?=>)`,
    ],
    text: "Never use isRecord" },
  { id: "ts-no-return-type", globs: ts, patterns: [String.raw`ReturnType<`],
    text: "Do not use `ReturnType<typeof fn>` — name the type explicitly" },
  { id: "ts-no-test-timers", globs: ["**/*.test.ts"],
    patterns: [String.raw`Bun\.sleep\(`, String.raw`\bsetInterval\(`, String.raw`\bsetTimeout\(`],
    text: "Do not use real timers (Bun.sleep, setTimeout, setInterval) in tests — drive time with fake timers instead" },
  { id: "ts-no-tiny-functions", globs: ts,
    patterns: [String.raw`(?m)\{\s*return [^;{}\n]+;?\s*\}|\b(?:const|let|var)\s+[\w$]+\s*=\s*(\([^)]*\)|[a-zA-Z_$][\w$]*)\s*=>\s*[^{\n]+$`],
    text: "Do not extract 1-2 line functions that only wrap an expression — inline them" },
  { id: "ts-promise-with-resolvers", globs: ts, patterns: [String.raw`new Promise\(`],
    text: "Use Promise.withResolvers() instead of new Promise() constructor" },
  { id: "ts-redundant-clear-guard", globs: ["**/*.{ts,tsx,js,jsx,mts,cts,mjs,cjs}"], ast: true,
    patterns: [String.raw`if\s*\(\s*[\w$.]+\s*(?:!==?\s*(?:null|undefined)\s*)?\)\s*\{?\s*clear(?:Timeout|Interval|Immediate)\(`],
    text: "Do not guard clearTimeout/clearInterval/clearImmediate with a truthiness or null/undefined check — they accept null and undefined" },
  { id: "ts-set-map", globs: ts, patterns: [String.raw`\bnew\s+(Set|Map)\b`],
    text: "Prefer Record<K, V> for small static literals; use Set/Map for anything dynamic" },
]

// src/tools/auto-generated-guard.ts (edit.blockAutoGenerated, on by
// default), AUTO_GENERATED_FILENAME_PATTERNS: names that mark a file as
// generated, matched on its base name.
export const generatedNames = String.raw`(?:^|/)(?:zz_generated\.[^/]*|[^/]*\.pb\.(?:go|cc|h|c|js|ts)|[^/]*_pb2\.py|[^/]*_pb2_grpc\.py|[^/]*\.gen\.(?:go|ts|js|py)|generated\.(?:go|ts|js|py)|[^/]*\.swagger\.json|[^/]*\.openapi\.json|[^/]*\.mocks?\.(?:go|ts|js))$`

export const generatedMessage =
  "Auto-generated files should not be edited directly. Instead: 1. Find the source file or generator configuration 2. Make changes to the source 3. Regenerate the file"

// A rule as data, lowered to akhook: its patterns are tested on `field` by
// Rust's regex, or by JS's when `js` is set.
export const when = ({ field, globs, patterns, unless }, js = false) => (fields) => {
  const test = js ? jsRegex : regex
  const value = field.split(".").reduce((ref, key) => ref[key], fields)
  const conds = [any(...patterns.map((p) => test(value, p)))]
  if (globs) conds.unshift(any(...globs.map((g) => glob(fields.file.path, g))))
  if (unless) conds.push(not(test(value, unless)))
  return conds.length === 1 ? conds[0] : all(...conds)
}
