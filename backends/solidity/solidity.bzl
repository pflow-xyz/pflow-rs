"""Helpers for //backends/solidity (BUILD files cannot define functions)."""

load("//standards:standards.bzl", "DIFFERENTIAL")

def solidity_files(s):
    """The files emit_standard writes for standard s, by its flag name."""
    out = {
        "sol": "%s/src/%s.sol" % (s, s),
        "harness": "%s/test/%sHarness.sol" % (s, s),
        "conformance": "%s/test/%s.conformance.t.sol" % (s, s),
    }
    if s in DIFFERENTIAL:
        out["differential"] = "%s/test/%s.differential.t.sol" % (s, s)
    return out
