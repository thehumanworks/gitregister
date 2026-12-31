# Skills model (M5-12, D113)

The bounded check of ARCHITECTURE §5.9 passed before product implementation.
The flake's TLC checked [Skills.cfg](../../../verification/models/skills/Skills.cfg)
with `scripts/qa/tla.sh one verification/models/skills/Skills.tla Skills.cfg`.
It visited 25,834 distinct states in 11 seconds, depth 20. The combined gate
belongs to the M5-12 report.

[Skills.tla](../../../verification/models/skills/Skills.tla) records eleven
deliberate faults, the property each broke and the trace length. Removing
the no-replace check can overwrite a winner after the initial look. Always
refusing when the link loses can report failure when the other writer
delivered exactly the right bytes. Checking the winner covers both cases.
There were no counterexamples to the adopted rules.

The model considers one destination, two commands with equal or distinct
bundles and an outside creator. It assumes stable ancestors and private
staging names, and checks interruption between steps. It gives no guarantee
against power loss. Termination assumes scheduling and returning I/O. The
[model index](../../../verification/models/README.md) maps the promises to
tests. Path checks, actual bytes and the implementation need those tests.
