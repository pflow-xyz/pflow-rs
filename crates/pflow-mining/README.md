# pflow-mining

Finds a Petri net in an event log (the Alpha algorithm and the Heuristic Miner),
and measures how well a log fits a net.

```rust
use pflow_eventlog::{parse_csv_str, CsvConfig};
use pflow_mining::{check_conformance, discover};

let log = parse_csv_str(
    "case_id,activity,timestamp\n\
     1,order,2026-01-01T09:00:00Z\n\
     1,ship,2026-01-02T09:00:00Z\n\
     2,order,2026-01-03T09:00:00Z\n\
     2,ship,2026-01-04T09:00:00Z\n",
    &CsvConfig::default(),
).unwrap();
let found = discover(&log, "alpha").unwrap();
let fit = check_conformance(&log, &found.net);
assert_eq!(fit.fitting_traces, 2);
```

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
