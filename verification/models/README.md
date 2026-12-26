# Protocol models

TLA+ models of gitregister's protocols, checked with TLC (`scripts/qa/tla.sh`; REQ-VER-007, DECISIONS D66, ARCHITECTURE §8.5). How they are written: the `protocol-models` skill (`.claude/skills/protocol-models/SKILL.md`).

A model checks the design, within small bounds. It does not check the code: the property tests named below do that, for the same promises.

| Model | Covers | Invariant or property | Property test that carries it |
|---|---|---|---|
