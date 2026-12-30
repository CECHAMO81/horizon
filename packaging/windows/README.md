# Windows packaging

## Fork packages (`.github/workflows/third-party.yml`)

The fork's `.github/workflows/third-party.yml` workflow runs weekly and on manual dispatch: it
rebases `third-party` onto upstream `main`, builds the Windows x64 launcher and its matching
patched `horizon-client` on the synced commit, and publishes a `third-party-YYYY-MM-DD-<short_sha>`
GitHub Release. A scheduled run with no new upstream commits skips the build, and a rebase
conflict fails without pushing. The workflow stages the bundled game folder `horizon-client/`
with:

- `horizon-client.exe`, `horizon-ctl.exe`, `horizon-prepare.exe`, `horizon-server.exe`
- `horizon-wasm-std.wasm` and the zero-length `.installed` completion marker
- `dxcompiler.dll` and its `DXC-*` licence/notice files from `tools/ci/fetch_dxc.py`

and packages two ZIPs:

- `horizon-windows-x64.zip`: extracts to `horizon-windows-x64/` with `horizon-launcher.exe` beside
  `horizon-client/`, plus `LICENSE`, `LICENSES/`, `THIRD_PARTY_NOTICES.md` and `PLAY.txt`.
- `horizon-launcher-setup-windows-x64.zip`: extracts to `horizon-launcher-setup-windows-x64/` with
  `horizon-launcher-setup.exe` (the launcher binary renamed) beside the same `horizon-client/` folder
  and documents. The setup archive is the downloadable installer: `horizon-launcher-setup.exe`
  copies its adjacent bundle to `horizon-client/` beside the installed launcher, checks that it is
  complete before and after copying, and refuses to install without it. Uninstall removes only the
  known bundle files and leaves files the player added.

The launcher looks for the bundle beside itself (`exe_path().parent().join("horizon-client")`), so
packaged fork builds always need it; the bundle is built by the same workflow and commit as the
launcher. `HORIZON_GAME_BIN` still overrides the game binary for tests. The release carries both
Windows ZIPs, the Linux packages, `horizon-source.tar.gz` (the corresponding source of the built
binaries) and their `SHA256SUMS`; the run also keeps them together as the `third-party-dist`
artifact.

The fork launcher does not replace itself. On Windows x64, `horizon-launcher update --check` and
`horizon-launcher update` update only the adjacent `horizon-client/` folder from the latest
`third-party-*` GitHub Release, checking the downloaded `horizon-windows-x64.zip` against the
release's `SHA256SUMS` first and keeping the existing bundle on any failure. The installed
release is recorded in `third-party-release.json` in the launcher's data folder, outside the
bundle. Updating the launcher binary itself still means installing a newer `horizon-windows-x64.zip`
or `horizon-launcher-setup-windows-x64.zip` from the fork's releases.

# Windows code signing (SignPath Foundation)

Windows 11 Smart App Control and Microsoft Defender SmartScreen block or warn about unsigned programs (#10354).
[SignPath Foundation](https://signpath.org/) signs open-source projects' Windows programs for free, and Horizon is one
of them. The private key stays with SignPath. Launcher releases are **not signed yet**: so far there is a test signing.

## Test signing

`.github/workflows/windows-signing.yml`, started by hand on `main`, publishes nothing:

1. `build` builds the x64 and ARM64 launchers as `launcher.yml` does.
2. `sign` sends both to SignPath in one request. It is the only job with SignPath's token, and runs no code from the
   repository.
3. `package` checks each file that comes back (signer, signature, version resource, architecture, `--version`) and
   puts the same file into the ZIP and the setup exe, which is the launcher under another name.

```sh
gh workflow run windows-signing.yml --ref main
```

The run's summary links the signing request. The files are the run's artifacts for three days. Their certificate is
self-signed, so Windows does not trust them: they are not for players.

## What SignPath asks for

- Every job of the run, up to the signing request, runs on a GitHub-hosted runner. `launcher.yml` tests on Blacksmith's,
  so the signing has a workflow of its own.
- The unsigned file is an artifact of that run.
- Only Horizon's own programs are signed.
- A person approves each release (`release-signing`). `test-signing` needs no approval.

## Setup

| Where | What |
| --- | --- |
| SignPath project `horizon` | Signing policies `test-signing` (self-signed certificate) and `release-signing` (`main` only; its certificate isn't issued yet) |
| Artifact configuration `windows-launcher` | A ZIP with `x64/horizon-launcher.exe` and optionally `arm64/horizon-launcher.exe`. Each must have the product name `Horizon Launcher` and the product version given as the parameter `version` (`launcher/build.rs` sets both) |
| GitHub environment `windows-signing` | Protected branches only; the secret `SIGNPATH_API_TOKEN` |

`launcher.yml` still has an older way to sign in its `sign` job. It is off, and must stay off: leave the repository
variable `SIGNPATH_ORGANIZATION_ID` unset. SignPath would refuse that run for its Blacksmith jobs.

## Checking a file

```powershell
Get-AuthenticodeSignature horizon-launcher-setup.exe | Format-List
signtool verify /pa /v horizon-launcher-setup.exe   # with the Windows SDK
```
