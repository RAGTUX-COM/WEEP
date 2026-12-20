# wasm-json: a pack for tests only

weep-pack's tests load this pack as a user's pack: `grammars/jsonw/` is tree-sitter-json
0.24.8 (MIT, `grammars/jsonw/LICENSE`; github.com/tree-sitter/tree-sitter-json) built to
WebAssembly. Its highlight query is the bundled JSON grammar's, so the tests can hold the Wasm
grammar's trees and spans against the native grammar's.

`jsonw.wasm` (5962 bytes, SHA-256 `564e489724cbcf9b4563cd758a7fb7f355f896b11127819ae9e8ef71e7c15e60`) was built from the
crate's published source (`tree-sitter-json-0.24.8.crate`, its `src/parser.c` as shipped) by
the tree-sitter CLI 0.27.3, which fetches wasi-sdk into its cache on first use:

```
cd tree-sitter-json-0.24.8
tree-sitter build --wasm -o jsonw.wasm .
```

On NixOS wasi-sdk's clang needs `libtinfo.so.6`: run it with ncurses' `lib` folder on
`LD_LIBRARY_PATH` (`nix-shell -p ncurses`). Two builds gave the same bytes.

The module exports `tree_sitter_json`; the folder's name, `jsonw`, is the name the rows use
(`json` is the bundled grammar's).
