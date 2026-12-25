# Example run records (synthetic)

These are actual JSON artifacts from the local `make demo` emulation on 2026-12-25, copied here as example outputs. They are synthetic (`"synthetic": true`, `runner_kind: "emulated"`, `image_identifier: "emulated:ubuntu-24.04"`), not customer evidence.

- `source.json` — source capture, `bash site/build.sh` exited 0 with a real `rsync` copied into a temporary PATH directory.
- `target.json` — target capture, same command/inputs, exited 127 (`MISSING_EXECUTABLE:rsync`) with the controlled PATH omitting `rsync`. `dpkg-query` was also absent from that restricted PATH, so package ownership is visibly `unknown`.
- `repaired.json` — repaired capture after restoring the real `rsync` in the controlled PATH; exited 0 with identical site file hashes.
- `pre-propose-findings.json` — findings produced by `compare` before `propose`; one suspected patchable `RM-MISSING-EXECUTABLE` finding plus three explicit non-findings.
- `candidate.patch` — the minimal unified diff produced by `propose`.

The corresponding final customer-facing HTML report is in `../customer-report/`.
