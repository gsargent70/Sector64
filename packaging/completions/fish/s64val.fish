# fish completion for s64val. Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run SECTOR64_BLESS=1 cargo test --test cli_docs

complete -c s64val -s h -l help -d 'Show what it is for and its usage'
complete -c s64val -s V -l version -d 'Show its version'
complete -c s64val -l map
complete -c s64val -l json
complete -c s64val -s r
complete -c s64val -l health
complete -c s64val -l repair
complete -c s64val -l all
complete -c s64val -l dry-run
complete -c s64val -s o -r -F
complete -c s64val -l relay
complete -c s64val -l dat
