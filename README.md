# SigmaOS-mergechanges

mergechanges-compatible merger — combines the Architecture:, Binary:,
Files:, and Checksums-* fields of a set of `.changes` files into one
merged `.changes` on stdout (or `-f` file output).

- **Category:** system / packaging tooling
- **Language:** Rust
- **Provides:** `mergechanges`

Part of the [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS)
multi-repository component ecosystem.

## Behaviour

```
mergechanges [-d] [-f] [-i|--indep] [-S|--source] <file1> <file2> [...]
```

- `-d`: delete input files after merging.
- `-f`: write `<package>_<version>_multi.changes` next to file1.
- `-i`: keep only source + architecture-independent packages.
- `-S`: keep only the source package.

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
