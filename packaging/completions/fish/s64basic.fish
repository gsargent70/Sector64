# fish completion for s64basic. Generated from CLI.md by tests/cli_docs.rs; edit CLI.md, then run SECTOR64_BLESS=1 cargo test --test cli_docs

complete -c s64basic -s h -l help -d 'Show what it is for and its usage'
complete -c s64basic -s V -l version -d 'Show its version'
complete -c s64basic -l dialect -x -a 'v2 3.5 4.0 7.0 simons'
complete -c s64basic -l load -x
complete -c s64basic -l renumber -x
complete -c s64basic -l keep-code -r -F
