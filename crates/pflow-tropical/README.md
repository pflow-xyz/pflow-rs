# pflow-tropical

Max-plus (tropical) algebra for Petri nets: matrices, the tropical eigenvalue,
and the classification of event graphs it is defined on. In a net of timed
steps the eigenvalue is the mean time of the slowest cycle.

```rust
use pflow_tropical::{eigenvalue, Matrix};

// Three steps in a ring, taking 2, 1 and 3.
let mut steps = Matrix::new(3, 3);
steps.set(0, 1, 2.0);
steps.set(1, 2, 1.0);
steps.set(2, 0, 3.0);
let (mean, ring) = eigenvalue(&steps).unwrap();
assert!((mean - 2.0).abs() < 1e-10);
assert_eq!(ring.len(), 3);
```

It also computes place and transition invariants from a dense matrix. Without
default features it depends on no other pflow crate.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
