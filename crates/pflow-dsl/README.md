# pflow-dsl

Token models written as S-expressions: a parser, an interpreter that builds a
`pflow_tokenmodel` schema, a builder, and a generator of Rust code.

```rust
let schema = pflow_dsl::parse_schema(r#"
  (schema counter
    (version v1.0.0)
    (states (state count :kind token :initial 5))
    (actions (action inc))
    (arcs (arc inc -> count)))
"#).unwrap();
assert_eq!(schema.name, "counter");
assert_eq!(schema.arcs.len(), 1);
```

`schema!` in [`pflow-macros`](https://crates.io/crates/pflow-macros) reads the
same text at compile time.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
