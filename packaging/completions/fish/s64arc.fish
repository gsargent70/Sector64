# fish completion for s64arc. Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run SECTOR64_BLESS=1 cargo test --test cli_docs

complete -c s64arc -s h -l help -d 'Show what it is for and its usage'
complete -c s64arc -s V -l version -d 'Show its version'
complete -c s64arc -n __fish_use_subcommand -f -a 'list extract'
