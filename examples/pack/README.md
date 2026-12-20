# A sample WEEP pack

A pack with code: one action and one test runner's dialect, in Rust, built into a
WebAssembly component. It is the place to start one of your own. The interface is
`crates/weep-plugin/wit/pack.wit` (WIT package `weep:pack@0.1.0`, experimental).
`docs/plugins.md` says what a pack is and what it may do.

What it does:

- **Count words** (`sample:word-count`) reads the active document and says how many words it
  has. It needs `readDocument`, the one capability `pack.toml` asks for.
- **The test runner `tap`** reads TAP lines (`ok 1 - name`, `not ok 2 - name`, `# SKIP`) into
  WEEP's test events, for the Tests tool.

Its world (in `src/lib.rs`) imports only `document` and `notify` and exports only `actions`
and `test-runner`. The host loads the parts a component exports, so a pack exports what it
has and nothing else.

## Build it

You need Rust with the `wasm32-unknown-unknown` target, a wasm linker (`lld`) and
`wasm-tools`. From this folder:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new target/wasm32-unknown-unknown/release/weep_sample_pack.wasm -o pack.wasm
```

On NixOS, nixpkgs' rustc ships the target and `nix-shell -p lld wasm-tools` supplies the
rest. From the repository's root, `jig pack-guest` builds this pack and the host's test
guest.

The folder is then a pack: `pack.toml` and `pack.wasm`. WEEP cannot install one yet (the
Plugins page is step 4 of `docs/plugins.md`); the host's tests load this `pack.wasm`.

## Make your own

Copy this folder. Choose an id of ASCII letters, digits and `-`, and use it as the folder's
name and the manifest's `id`. Write a world that imports what the pack uses and exports the
parts it has, and implement them. Ask in `[capabilities]` only for what it needs:
`readDocument`, `editDocument`, `readWorkspace`, `writeWorkspace`, `data`, and
`processes = ["program", ...]` for the programs it starts. Anything else stops the pack
from loading.

A call has a time budget of about 100 ms (a check about 10 ms). A call that runs past it or
traps is reported, and the pack is started again with fresh memory. A process the pack
starts runs outside the call: the action returns, and its `resume` is called when the
process has output or has ended.
