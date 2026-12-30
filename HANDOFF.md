# Handoff card format

A handoff card is a short Markdown note written before a long coding session ends.
The next agent reads it first. `shiftnote` validates the card with deterministic
text rules only: it never calls a model, never guesses semantics, never edits
files, and never uses the network.

## File layout

Place the card next to a `constraints.md` file containing the user's hard
constraints, one constraint per line. The validator reads `constraints.md` from
the same directory by default, or from the path passed to `--constraints`.
Blank lines in `constraints.md` are ignored; every other line must appear
verbatim as its own line inside the Hard constraints section.

The five level-2 headings must be present exactly once, in the fixed order
listed below. Level-2 headings inside fenced code blocks are ignored.

## Section 1: Verified

Heading: `## Verified`

Write only facts that were actually observed in this session, with the command
or action that produced them and the observed result. Keep each fact on its own
bullet line.

Do not write intentions, guesses, or unverified claims here. Do not move an
assumption into this section without evidence.

## Section 2: Assumptions

Heading: `## Assumptions`

Write things believed to be true that have not been proven in this session, and
state what would falsify them if useful.

Do not use completion words (`done`, `verified`, `passed`, `confirmed`, `fixed`)
in this section. Such words trigger a warning because they make an assumption
look verified. If an item is truly proven, move it to Verified with evidence.

## Section 3: Hard constraints (verbatim)

Heading: `## Hard constraints (verbatim)`

Copy every line of `constraints.md` verbatim, as its own line, in the same
characters and order. These are the user's original words.

Do not rewrite, translate, summarize, merge, split, re-punctuate, or paraphrase
a single line. Do not add bullets or prefixes to the copied lines. A rewritten
or missing line is an error, and the report names the missing line number from
`constraints.md`.

## Section 4: Next step

Heading: `## Next step`

Write at least one concrete action the next agent should take first, specific
enough to execute without re-deriving the whole session.

Do not leave this section empty and do not write vague phrases such as
"continue the work".

## Section 5: Do not touch

Heading: `## Do not touch`

List at least one bullet item naming files, paths, commands, or actions that
must remain untouched (for example, publishing steps, remote repositories, or
files owned by the user).

Do not leave this section empty.

## English facade

Filenames, source code comments, the README main title, `Description:` lines,
and `Topics:` lines must use English ASCII characters. Chinese characters in
those positions are errors. Any Chinese fragment reported in CLI output is
escaped as `\uXXXX` so the terminal output stays ASCII-only.

Directories named `.git`, `node_modules`, `dist`, `build`, `target`, and
`.undostack` are skipped during traversal.

## Template

Start from `templates/HANDOFF.template.md` or run `shiftnote --template`.
