# pflow-cli

`pflow`, a command-line tool for Petri nets: make one from a template, check it,
ask whether a property holds, run it and draw it.

```sh
cargo install pflow-cli

pflow create sir --output sir.json
pflow validate sir.json
pflow simulate sir.json --time 100 --output results.json
pflow plot results.json --output plot.svg
```

`pflow help` lists every command. They match go-pflow's `pflow`, except `sweep`,
which is not ported. Nets drawn on [pflow.xyz](https://pflow.xyz) work as input.

Part of [pflow-rs](https://github.com/pflow-xyz/pflow-rs). MIT.
