# fish completion for s64ls. Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run SECTOR64_BLESS=1 cargo test --test cli_docs

complete -c s64ls -s h -l help -d 'Show what it is for and its usage'
complete -c s64ls -s V -l version -d 'Show its version'
complete -c s64ls -l json
complete -c s64ls -l petscii
complete -c s64ls -l partitions
complete -c s64ls -l partition -x
complete -c s64ls -s r
