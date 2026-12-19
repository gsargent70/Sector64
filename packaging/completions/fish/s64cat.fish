# fish completion for s64cat. Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run SECTOR64_BLESS=1 cargo test --test cli_docs

complete -c s64cat -s h -l help -d 'Show what it is for and its usage'
complete -c s64cat -s V -l version -d 'Show its version'
complete -c s64cat -n __fish_use_subcommand -f -a 'update find dups list'
complete -c s64cat -l forget -x
complete -c s64cat -l json
complete -c s64cat -l files
