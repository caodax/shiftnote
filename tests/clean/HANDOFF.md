## Verified

- cargo test --offline passed on the local stable toolchain.
- shiftnote tests/clean returned exit code 0 with no findings.

## Assumptions

- The next agent has the same local Rust stable toolchain available.

## Hard constraints (verbatim)

Never push to any remote repository.
Never call network APIs or open a browser.
Never modify files outside the project directory.

## Next step

- Run the local self-check commands and hand the report to the user for acceptance.

## Do not touch

- Do not publish any repository or generate remote addresses.
- Do not modify files outside the project directory.
