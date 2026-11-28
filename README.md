# akhook

**Cross-agent hook rule engine for Claude Code, Codex and OpenCode.**

[![Rust](https://img.shields.io/badge/rust-edition%202024-orange?logo=rust)](Cargo.toml)
[![Agents](https://img.shields.io/badge/agents-Claude%20Code%20%7C%20Codex%20%7C%20OpenCode-blue)](#支持的-agent)

akhook 让你在项目里用一份 `.akhook.yml` 写规则，由各个 coding agent 的 hook 调用同一个规则引擎：

- 在工具执行前（`PreToolUse`）检查文件变更、shell 命令和任意工具调用，命中时拒绝、请用户确认，或交给脚本决定；
- 在用户提交 prompt、agent 结束一轮时运行生命周期命令，为这一轮补充上下文；
- 跨 agent 运行 agent 插件里的 hook，插件的 hook 只需声明一次。

```mermaid
flowchart LR
    A["Claude Code / Codex / OpenCode"] -- "hook 事件 JSON (stdin)" --> B["akhook &lt;agent&gt; hook &lt;event&gt;"]
    B --> C["agent adapter<br/>规范化为候选操作"]
    C --> D["规则引擎<br/>preset + 用户 + 项目 + 附加配置"]
    C --> P["agent 插件的 hooks"]
    D --> E{"决策"}
    P --> E
    E -- "allow / deny / ask / 补充上下文 (stdout)" --> A
```

## 支持的 agent

| agent | `akhook init` 写入（项目） | `akhook init --global` 写入（用户） | `ask` 的处理 |
|---|---|---|---|
| Claude Code | `.claude/settings.json` | `~/.claude/settings.json` | agent 直接询问用户 |
| Codex | `.codex/hooks.json` | `~/.codex/hooks.json` | 一次性授权（`akhook approval`） |
| OpenCode | `.opencode/plugins/akhook.js` | `~/.config/opencode/plugins/akhook.js` | 一次性授权（`akhook approval`） |

Claude Code 和 Codex 登记 `PreToolUse`、`UserPromptSubmit`、`Stop` 三个 command hook，不带 `matcher`，每次工具调用都交给 akhook。OpenCode 没有 command hook，`init` 安装一个 JS 插件，把插件事件转给 `akhook opencode hook <event>`。

## 安装

```sh
cargo install --path .
```

`init` 要求 `akhook` 已在 `PATH` 上，因为登记的 hook 命令直接使用这个名字。

```sh
akhook init                     # 创建 .akhook.yml，交互选择要安装 hook 的 agent
akhook init --agent claude      # 不交互，指定 agent（可重复：claude / codex / opencode）
akhook init --global            # 创建用户级配置，并在用户设置里安装全局 hook
```

重复运行 `init` 不会重复添加登记，也不改动已有的其他 hook。某个 agent 已经全局登记时，项目 `init` 只创建 `.akhook.yml`，避免同一次调用运行两遍。用户级配置位于系统配置目录下的 `akhook/akhook.yml`，`init` 会打印实际路径。

## 快速上手

在项目根目录的 `.akhook.yml` 里写规则：

```yaml
version: 1
presets: [omp]                      # 可选：启用随包提供的 omp 规则
rules:
  - id: no-dbg-macro
    on: file_change
    paths: ["**/*.rs"]
    actions: [create, modify]
    checks:
      - regex: '\bdbg!\s*\('
    message: 请移除调试用的 dbg! 宏。

  - id: push
    on: shell_exec
    action: ask
    checks:
      - argv: [git, push]
    message: 推送需要用户确认。
```

之后 agent 每次写入 Rust 文件、执行 shell 命令前都会经过这些规则：新增内容里出现 `dbg!(` 时调用被拒绝，`message` 作为原因交给 agent；`git push` 则先请用户确认。

运行时 akhook 从 hook 事件的 `cwd` 向上查找最近的 `.akhook.yml`，再与用户级配置合并。更多可直接复制的配置见 [examples/](examples/README.md)。

## 功能

### 三类工具规则

`on` 指规范化后的操作，而不是某个 agent 的工具名，所以同一条规则在各 agent 上都生效。

| `on` | 检查对象 | 可用的过滤与条件 |
|---|---|---|
| `file_change` | 文件的创建、修改、删除（Claude/OpenCode 的 Edit/Write，Codex 的 `apply_patch`） | `paths`、`actions`；`regex`、`ast`、`command` |
| `shell_exec` | shell 工具提交的命令文本 | `regex`、`argv`、`command` |
| `tool_call` | 任意工具调用（包括 MCP 工具和宿主自己的工具） | `tools`（工具名 glob）；`regex`（匹配参数的 JSON）、`command` |

`checks` 中任一条件命中即命中规则：

- `regex`：Rust 正则。文件规则只检查本次新引入的内容。
- `ast`：内嵌 ast-grep，`{language, pattern}`，`language` 可省略并按路径推断。
- `argv`：按解析后的命令参数匹配，见下节。
- `command`：外部检查器，`{argv, timeout_ms}`，直接启动程序（不经过 shell），stdin 收到候选操作 JSON，stdout 返回 `{"matched": true|false, "message": "..."}`。

顶层 `shell_tools` 可以把宿主自己的 shell 工具（工具名 → 存放命令的参数名）也当作 `shell_exec`：

```yaml
shell_tools:
  run_shell: command
rules:
  - id: no-delete-prod
    on: tool_call
    tools: ["mcp__github__*"]
    checks:
      - regex: '"repo":"prod"'
    message: 不要动生产仓库。
```

### argv 匹配

`argv` 只用于 `shell_exec`。命令先用 tree-sitter-bash 拆成简单命令：列表、管道、子 shell、命令替换，以及 `sh`/`bash`/`zsh`/`dash`/`ksh -c` 的脚本参数都会展开；参数去掉引号与转义。第一项与程序名的 basename 比较，其余各项须按顺序出现，可以不相邻；每一项可以是一个词，也可以是备选词列表。

```yaml
- id: gh-write
  on: shell_exec
  checks:
    - argv: [gh, [pr, issue], [merge, close, comment]]
  message: gh 只能用于读取。
```

`gh -R a/b pr merge 1` 会命中；`echo gh pr merge` 里的 `gh` 只是参数，不会命中。

### 动作：deny / ask / decide

规则命中后的动作由 `action` 或 `decide` 决定，两者不能同时填写；都不填时为 `deny`。

- `action: deny`：拒绝工具调用，`message` 作为原因交给 agent。
- `action: ask`：请用户确认。Claude Code 直接询问；Codex 和 OpenCode 无法自己询问，akhook 记下请求并拒绝本次调用，用户运行 `akhook approval grant <id>` 后，十分钟内相同的调用放行一次。`ask_instruction` 可以替换给 agent 的说明，其中的 `{request_id}` 会被替换为请求 ID。
- `decide`：与 `command` 相同的 `{argv, timeout_ms}`，规则命中后运行，stdout 返回 `{"action": "allow"|"deny"|"ask", "message": "..."}`。

```yaml
- id: push-protected
  on: shell_exec
  checks:
    - argv: [git, push]
  decide:
    argv: [/opt/hooks/push-target]
    timeout_ms: 5000
  message: 不能推送到受保护分支。
```

同一次调用中只要有一条规则为 `deny` 就拒绝；否则有 `ask` 就请用户确认。

### 生命周期规则：prompt_submit / stop

`on: prompt_submit`（用户提交 prompt）和 `on: stop`（agent 结束一轮）的规则不做检查，只运行 `run` 里的命令（`{argv, timeout_ms}`）。stdin 是带 `event`、`cwd`、`prompt` 等字段的 JSON；`prompt_submit` 的命令在 stdout 输出 `{"context": "..."}`，就会作为这一轮的附加上下文。

```yaml
- id: memory/recall
  on: prompt_submit
  run:
    argv: [./hooks/recall]
    timeout_ms: 5000
```

与工具规则相反，生命周期规则从不挡住 agent：命令出错、超时或输出无效时，akhook 只在 stderr 报告，这一轮照常进行。

### Presets

`presets: [omp]` 启用随包提供的 [omp 规则](presets/omp/README.md)（来自 oh-my-pi v18.2.11 的 27 条内置规则），规则 ID 形如 `omp/<原规则名>`，命中时统一为执行前拒绝。用 `disabled_rules` 关掉不需要的：

```yaml
presets: [omp]
disabled_rules: [omp/rs-box-leak]
```

规则按 ID 合并：项目规则覆盖用户级规则，用户级规则覆盖 preset。

### Agent 插件

`plugins` 列出 agent 插件（Claude Code 与 Codex 共用的插件目录结构），akhook 读取插件的 `hooks/hooks.json` 或 manifest 中声明的 hooks，并在任何 agent 上运行其中的 `command` hook：

```yaml
plugins:
  - dir: ./plugins/my-plugin          # 本地目录，相对于这份配置
  - git: https://github.com/example/plugin.git
    rev: 0123456789abcdef0123456789abcdef01234567   # 必须是完整的小写 commit SHA
    path: plugins/hooks               # 可选：仓库内的子目录
```

Git 插件按（仓库，提交）检出一次并缓存（`AKHOOK_CACHE_DIR`，默认在系统缓存目录下），之后离线也能用。`akhook plugins sync` 拉取尚未缓存的插件，并列出每个插件的 hook 以及哪些 agent 会运行它们。

插件的决策与规则合并：任一方拒绝即拒绝，否则任一方要求确认即确认。

### 附加配置

```sh
akhook --add-config-path /etc/akhook/platform.yml claude hook pre_tool_use
AKHOOK_ADDITIONAL_CONFIG_PATH=/etc/akhook/a.yml:/etc/akhook/b.yml akhook codex hook pre_tool_use
```

附加配置先取 `AKHOOK_ADDITIONAL_CONFIG_PATH`（按系统路径列表分隔）中的各路径，再取每个 `--add-config-path`，按顺序在用户级和项目配置之后合并。用户级与项目配置的 `disabled_rules` 和同 ID 规则都影响不到附加配置的规则，因此平台可以用它下发项目配置关不掉的规则。显式给出的附加配置不存在时视为错误。

## 命令一览

```text
akhook init [--global] [--agent <claude|codex|opencode>]...
akhook <claude|codex|opencode> hook <event>   # 由 agent 调用：stdin 读事件，stdout 写决策
akhook approval show <id>                     # 查看一条待确认请求（JSON）
akhook approval grant <id>                    # 放行该调用一次，十分钟内有效
akhook plugins sync                           # 拉取插件并列出其 hooks
```

所有命令都接受可重复的全局参数 `--add-config-path <PATH>`。

## 文档

- [规则示例](examples/README.md)：regex、shell 与 AST 规则，可直接复制为 `.akhook.yml`。
- [架构与接口](docs/design.md)：完整的配置格式、合并顺序、外部检查器协议与代码结构。
- [Agent hooks](docs/agent-hooks.md)：Claude Code 与 Codex hook 的能力与差异。
- [TTSR 参考](docs/ttsr.md)：akhook 借鉴的流式规则机制，以及 hook 做不到的部分。
