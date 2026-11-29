// omp's built-in rules, for Claude Code. Most are fixed: Rust matches them
// and JS never runs. Three need JS: a regex Rust cannot read, a file's header
// on disk, and a count kept across calls. README.md lists what is ported,
// what is not, and why.
import { readFileSync } from "node:fs"
import { isAbsolute, join } from "node:path"

import { defineConfig } from "akhook"
import { context, deny } from "akhook/then"
import { all, eq, glob, regex } from "akhook/when"

import { generatedMessage, generatedNames, interceptor, jsRegex, redirect, ttsr, when } from "./omp.js"

export default defineConfig([
  // The bash interceptor: commands that have a dedicated tool.
  ...interceptor.map((rule) => ({
    id: rule.id,
    on: "tool.before",
    when: when({ field: "command", ...rule }),
    then: deny(rule.message),
  })),
  {
    id: redirect.id,
    on: "tool.before",
    when: ({ command }) => jsRegex(command, redirect.pattern),
    then: deny(redirect.message),
  },

  // TTSR: the call runs, and the model is told the rule.
  ...ttsr.map((rule) => ({
    id: rule.id,
    on: "tool.before",
    when: when({ field: "file.added", ...rule }),
    then: context(`omp rule ${rule.id}: ${rule.text}`),
  })),

  // The auto-generated file guard, by name.
  {
    id: "generated-name",
    on: "tool.before",
    when: ({ file }) => all(eq(file.action, "write"), regex(file.path, generatedNames)),
    then: deny(`this file name marks it as generated. ${generatedMessage}`),
  },
  // And by the marker in its header comment, which only the file on disk has.
  {
    id: "generated-header",
    on: "tool.before",
    when: ({ file }) => all(eq(file.action, "write"), glob(file.path, headed)),
    then: ({ cwd }, matches) => {
      for (const { file } of matches) {
        const marker = generatedMarker(isAbsolute(file.path) ? file.path : join(cwd, file.path))
        if (marker) return deny(`${file.path} is generated (detected marker: "${marker}"). ${generatedMessage}`)
      }
    },
  },

  // The tool-call loop guard: the same call, with the same input, five
  // times in a row.
  {
    id: "tool-call-loop",
    on: "tool.after",
    then: async ({ tool }, matches, { state }) => {
      const call = JSON.stringify([tool.name, canonical(tool.input)])
      const { count } = await state.session.update("tool-call-loop", (last) => ({
        call,
        count: last?.call === call ? last.count + 1 : 1,
      }))
      if (count !== LOOP_THRESHOLD) return
      return context(
        `You called \`${tool.name}\` ${count} consecutive times with identical arguments: \`${summary(call, 400)}\`. ` +
          `NEVER call \`${tool.name}\` with those arguments again this turn. Use different arguments, choose another tool, or summarize findings and yield if complete.`,
      )
    },
  },

  // Merge conflicts in what Read returned.
  {
    id: "conflict-markers",
    on: "tool.after",
    when: ({ tool }) =>
      all(eq(tool.name, "Read"), regex(tool.output.file.content, /^<<<<<<<(?: .*)?$[\s\S]*?^=======$[\s\S]*?^>>>>>>>(?: .*)?$/m)),
    then: context("the file read has unresolved merge conflicts: resolve each <<<<<<< ======= >>>>>>> block before going on"),
  },
])

// src/session/stream-guards.ts and model.toolCallLoopGuard.threshold.
const LOOP_THRESHOLD = 5

const canonical = (value) =>
  Array.isArray(value)
    ? value.map(canonical)
    : value && typeof value === "object"
      ? Object.fromEntries(Object.keys(value).sort().map((key) => [key, canonical(value[key])]))
      : value

const summary = (text, limit) => {
  const flat = text.replace(/\s+/g, " ").trim()
  return flat.length > limit ? `${flat.slice(0, limit)}…` : flat
}

// src/tools/auto-generated-guard.ts: the comment styles a file's header may
// be in, the first 1024 bytes and 40 lines read, and the markers.
const STYLES = {
  slash: "c,cc,cpp,cs,dart,go,h,hpp,java,js,jsx,kt,kts,mjs,cjs,php,rs,scala,swift,ts,tsx",
  hash: "py,rb,sh,bash,zsh,yml,yaml,toml,ini,cfg,conf,env,pl,r",
  sql: "sql",
  html: "html,htm,xml,svg,xhtml",
}
const NAMED = { dockerfile: "hash", makefile: "hash", justfile: "hash" }
const headed = `**/{${[
  ...Object.values(STYLES).flatMap((exts) => exts.split(",").map((ext) => `*.${ext}`)),
  ...Object.keys(NAMED).flatMap((name) => [name, name[0].toUpperCase() + name.slice(1)]),
].join(",")}}`

const GENERATOR =
  "(?:protoc(?:-gen-[\\w-]+)?|sqlc|buf|swagger(?:-codegen)?|openapi(?:-generator)?|grpc-gateway|mockery|stringer|easyjson|deepcopy-gen|defaulter-gen|conversion-gen|client-gen|lister-gen|informer-gen|kysely-codegen|napi-rs)"
const MARKERS = [
  /@generated\b/i,
  /\bcode\s+generated\s+by\s+[a-z0-9_.-]+/i,
  /\bthis\s+file\s+was\s+automatically\s+generated\b/i,
  new RegExp(`\\bgenerated\\s+by\\s+${GENERATOR}\\b`, "i"),
]

const styleOf = (path) => {
  const name = path.toLowerCase().split("/").pop()
  if (NAMED[name]) return NAMED[name]
  const ext = name.includes(".") ? name.split(".").pop() : ""
  return Object.keys(STYLES).find((style) => STYLES[style].split(",").includes(ext))
}

function generatedMarker(path) {
  let content
  try {
    content = readFileSync(path, "utf8").slice(0, 1024)
  } catch {
    return undefined // a new file has no header yet
  }
  const header = headerComment(content.replace(/^﻿/, ""), styleOf(path))
  for (const marker of MARKERS) {
    const found = marker.exec(header)
    if (found) return found[0]
  }
}

// The leading comment block, in the file's style.
function headerComment(content, style) {
  const opens = { slash: ["//", "/*"], hash: ["#"], sql: ["--"], html: ["<!--"] }[style] ?? []
  const closes = { "/*": "*/", "<!--": "-->" }
  const lines = []
  let closing
  for (const [index, line] of content.split(/\r?\n/).slice(0, 40).entries()) {
    const trimmed = line.trim()
    if (index === 0 && trimmed.startsWith("#!")) continue
    if (closing) {
      lines.push(trimmed)
      if (trimmed.includes(closing)) closing = undefined
      continue
    }
    if (!trimmed) {
      if (lines.length) lines.push("")
      continue
    }
    const open = opens.find((o) => trimmed.startsWith(o))
    if (!open) break
    lines.push(trimmed)
    if (closes[open] && !trimmed.includes(closes[open])) closing = closes[open]
  }
  return lines.join("\n")
}
