# fish completion for s64write. Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run SECTOR64_BLESS=1 cargo test --test cli_docs

complete -c s64write -s h -l help -d 'Show what it is for and its usage'
complete -c s64write -s V -l version -d 'Show its version'
complete -c s64write -n __fish_use_subcommand -f -a 'format add delete rename name lock unlock move separator menu type address deleted undelete import unzip build'
complete -c s64write -l force
