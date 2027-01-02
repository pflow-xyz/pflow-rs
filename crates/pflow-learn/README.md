# pflow-learn

Fits a Petri net's rates to observed data: sensitivities (forward and adjoint),
losses with gradients, and four optimizers (Adam, gradient descent,
Nelder-Mead and coordinate descent).

```rust
use pflow_core::PetriNet;
use pflow_learn::{fit_mse, Dataset, FitOptions, LearnableProblem, ScalarRateFunc};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

// A decays into B. What rate fits what we saw?
let net = PetriNet::build()
    .place("A", 10.0)
    .place("B", 0.0)
    .transition("decay")
    .arc("A", "decay", 1.0)
    .arc("decay", "B", 1.0)
    .done();
let start = net.set_state(None);
let mut problem = LearnableProblem::new(net, start, [0.0, 2.0]);
problem.set_rate_func("decay", Rc::new(RefCell::new(ScalarRateFunc::new(0.3))));

let times = vec![0.5, 1.0, 1.5];
let seen = times.iter().map(|t: &f64| 10.0 * (-0.7 * t).exp()).collect();
let data = Dataset::new(times, HashMap::from([("A".into(), seen)]), vec!["A".into()]).unwrap();
let fitted = fit_mse(&problem, &data, &FitOptions::default()).unwrap();
assert!((fitted.params[0] - 0.7).abs() < 0.05);
```

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
