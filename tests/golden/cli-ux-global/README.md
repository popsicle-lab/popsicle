# cli-ux global multi-project + installer

> **Scope**: `~/.popsicle/global.json`, `popsicle project *`, global `--project`, `scripts/install.sh` (PDR-011)

## Run

```bash
bash tests/golden/cli-ux-global/run-all.sh
```

| Script | Checks |
|---|---|
| golden-001 | project registry and `--project` resolution |
| golden-002 | `scripts/install.sh` installs popsicle from a release archive and the pinned intent (sha256 verified, offline against a local server); a checksum mismatch fails |
