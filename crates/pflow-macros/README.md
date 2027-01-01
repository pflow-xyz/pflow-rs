# pflow-macros

`schema!` reads a token model at compile time. A mistake in the text is a
compiler error, and nothing is parsed when the program runs.

```rust
use pflow_macros::schema;

let s = schema!(r#"
  (schema counter
    (version v1.0.0)
    (states (state count :kind token :initial 5))
    (actions (action inc))
    (arcs (arc inc -> count)))
"#);
assert_eq!(s.name, "counter");
```

The code it writes names `pflow_tokenmodel`, so add
[`pflow-tokenmodel`](https://crates.io/crates/pflow-tokenmodel) to your
dependencies too. With the [`pflow`](https://crates.io/crates/pflow) crate,
`pflow::schema!` needs nothing else.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
