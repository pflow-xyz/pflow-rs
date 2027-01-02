# pflow-eventlog

Reads process event logs, from CSV or JSON Lines: which case, which activity,
when, and who did it.

```rust
use pflow_eventlog::{parse_csv_str, CsvConfig};

let log = parse_csv_str(
    "case_id,activity,timestamp\n\
     1,order,2026-01-01T09:00:00Z\n\
     1,ship,2026-01-02T09:00:00Z\n\
     2,order,2026-01-03T09:00:00Z\n",
    &CsvConfig::default(),
)?;
assert_eq!(log.num_cases(), 2);
assert_eq!(log.activities(), ["order", "ship"]);
# Ok::<(), pflow_eventlog::Error>(())
```

[`pflow-mining`](https://crates.io/crates/pflow-mining) finds a Petri net in
such a log.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
