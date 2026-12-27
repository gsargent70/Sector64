# fish completion for s64extract. Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run SECTOR64_BLESS=1 cargo test --test cli_docs

complete -c s64extract -s h -l help -d 'Show what it is for and its usage'
complete -c s64extract -s V -l version -d 'Show its version'
complete -c s64extract -l list -x -a 'v2 3.5 4.0 7.0 simons'
complete -c s64extract -l text
complete -c s64extract -l asm -x -a '64tass acme'
complete -c s64extract -l partition -x
complete -c s64extract -s r
complete -c s64extract -s d
