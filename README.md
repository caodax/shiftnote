# shiftnote

The note you leave for the next agent, with your constraints still verbatim.

`shiftnote` is a single-file Rust CLI with zero third-party dependencies, plus a
handoff-card format for long coding sessions. Before a session ends, write one
card that captures what is verified, what is still an assumption, the user's
hard constraints copied word for word, the next step, and what must never be
touched. The validator applies five deterministic text rules. It does not call
a model, guess semantics, use the network, execute tested code, or modify any
user file.

Pairs with lowbar, undostack, unbuilt and i18n-gate.

## Usage

Build locally with the stable Rust toolchain:

```sh
cargo build --release --offline
cargo test --offline
```

Run the validator against a handoff card file or a directory of cards:

```sh
shiftnote [OPTIONS] <PATH>
```

When `<PATH>` is a directory, `shiftnote` walks it recursively and skips
`.git`, `node_modules`, `dist`, `build`, `target`, and `.undostack`. Only `.md`
files are treated as handoff cards, when they contain at least one of the five
required level-2 headings outside fenced code blocks, have a `.handoff.md`
suffix, or have a filename with Chinese characters (reported under rule 5).
Blank templates (`*template*.md` or files containing the
`<copy each line of constraints.md` placeholder) are facade-checked but not
validated as filled cards. Rules 1-4 validate the card's sections; rule 5
checks the English facade of every scanned file.

## Rules

| # | Rule | Severity | What is checked |
| --- | --- | --- | --- |
| 1 | `sections` | error | All five headings are present exactly once, in fixed order: `## Verified`, `## Assumptions`, `## Hard constraints (verbatim)`, `## Next step`, `## Do not touch`. |
| 2 | `constraints-verbatim` | error | Every non-blank line of `constraints.md` beside the card (or `--constraints <PATH>`) appears verbatim as its own line in Hard constraints. Missing, rewritten, summarized, or merged lines are errors and include the missing line number. |
| 3 | `assumptions-no-completion` | warning | No completion word (`done`, `verified`, `passed`, `confirmed`, `fixed`) in Assumptions entries. |
| 4 | `nonempty-sections` | error | Next step is not empty; Do not touch has at least one item. |
| 5 | `english-facade` | error | English ASCII facade: filenames, source code comments, README main title, `Description:` lines, and `Topics:` lines must not contain Chinese characters. Chinese fragments in output are escaped as `\uXXXX`. |

See `HANDOFF.md` for the full per-section writing rules and
`templates/HANDOFF.template.md` for a blank starting point.

## Options and examples

Default human-readable report (`file / line / rule / severity / hint`):

```sh
shiftnote tests/dirty
```

Machine-readable JSON with fixed fields
(`file / line / rule / snippet / severity / hint`), preserving the original
snippet with Chinese characters escaped as `\uXXXX`:

```sh
shiftnote --json tests/dirty
```

Append one actionable English fix instruction to every finding:

```sh
shiftnote --fix-hint tests/dirty
```

Print the blank five-section template and exit 0:

```sh
shiftnote --template
```

Use an explicit constraints file instead of `constraints.md` beside each card:

```sh
shiftnote --constraints ./constraints.md ./HANDOFF.md
```

Options may be combined, for example `shiftnote --json --fix-hint ./HANDOFF.md`.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | No errors (clean, or warnings only). |
| `1` | At least one error. |
| `2` | Invalid arguments; English usage is printed to stderr. |

## Agent integration

Paste this into a session-closing hook after writing the handoff card and the
`constraints.md` file. A warning does not fail the hook; an error does.

```sh
# Replace ./shiftnote with the built binary path used in your environment.
./shiftnote --fix-hint "$SESSION_DIR" || exit 1
```

For machine-readable reporting in CI or an agent harness:

```sh
./shiftnote --json --fix-hint "$SESSION_DIR"
```

## 中文说明

`shiftnote` 是一个零第三方依赖的单文件 Rust 命令行工具，配套一份会话交接卡格式约定。
在长时间会话结束前，把「已验证的事实、仍是假设的内容、用户硬约束原话、下一步动作、绝不能碰的东西」
写成一张交接卡，留给下一班 coding agent 阅读。校验器只做确定性文本规则检查，不调用模型，
不猜测语义，不联网，不执行被测代码，也不修改用户文件。

五条规则依次为：五格齐全且顺序固定；硬约束必须与同目录 `constraints.md`（或 `--constraints` 指定文件）
逐行逐字一致，缺失或被改写会报出缺失行号；Assumptions 格出现 done / verified / passed / confirmed / fixed
等完成态词报 warning；Next step 与 Do not touch 不能为空且 Do not touch 至少一条；
文件名、源码注释、README 主标题、Description 行与 Topics 行必须是英文门面，
输出中的中文片段一律转义为 `\uXXXX`。

常用命令：`cargo build --release --offline` 构建，`cargo test --offline` 跑内置测试，
`shiftnote tests/dirty` 输出人类可读清单，`shiftnote --json tests/dirty` 输出固定字段 JSON，
`shiftnote --fix-hint tests/dirty` 为每条问题附加英文修正指令，`shiftnote --template` 打印空白模板，
`shiftnote --constraints ./constraints.md ./HANDOFF.md` 指定硬约束来源。
有 error 退出码为 1，只有 warning 或全干净为 0，参数错误为 2。

格式约定全文见 `HANDOFF.md`，空白模板见 `templates/HANDOFF.template.md`，
干净与故意样本分别在 `tests/clean` 与 `tests/dirty`。

## Publishing metadata

Repo name: `shiftnote`
Description: A zero-dependency CLI and handoff-card format that keeps user constraints verbatim across agent sessions.
Topics: cli, agent-skills, context-management, handoff, open-source, no-dependencies
Visibility: public
Repository: https://github.com/caodax/shiftnote
