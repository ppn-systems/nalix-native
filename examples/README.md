# Examples

The packets of a small chat application, declared in C# and generated for every language.

| | |
| :--- | :--- |
| [`contracts`](contracts) | The packets and a service in C#, written by hand |
| [`c`](c), [`rust`](rust), [`ts`](ts), [`python`](python) | What [NxProto](../nxproto) made of them, with tests |

Build [`clients/ts`](../clients/ts) before `npm test` in `ts`, whose file for the service uses it.

The guides in [`docs`](../docs/README.md) use these packets. After a change to the contracts, run
[`scripts/generate-code.sh`](../scripts/generate-code.sh).
