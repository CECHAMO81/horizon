# Third-party accounts (Yggdrasil and authlib-injector)

Horizon can sign in with an account from a third-party Yggdrasil service instead of a Microsoft
account: LittleSkin, Ely.by, or any server that implements the
[Yggdrasil API](https://yushijinhun.github.io/authlib-injector/) and publishes authlib-injector
metadata. The launcher uses that account for both Horizon sessions and Minecraft: Java Edition
instances; no Microsoft account is needed while it is signed in.

## Signing in (GUI)

Settings → Account has **Third-party service**, and the owner gate (the screen Play opens when no
account can play) has the same button. The form asks for:

- **Service**: `littleskin`, `ely.by`, or the service's base URL. A bare host gets `https://`;
  LittleSkin's URL is `https://littleskin.cn/api/yggdrasil` and Ely.by's is
  `https://authserver.ely.by/api/authlib-injector`.
- **Username or email** and **password**, as the service's own login page asks for them.

Sign in creates the account, selects it, and marks it playable (`owns: true`). The password is
forgotten as soon as the request starts; the service's access token, client token, profile
textures and allowed skin domains are kept in the keychain (or the launcher's secrets file where
there is no keychain) under `<uuid>@<sha1(service)>`. `accounts.json` keeps only the name, UUID
and service URL.

The sign-in runs in the background, so the window keeps working. The owner gate and Settings show
"Signing in with LittleSkin…" (or the service's name) until it finishes; a refusal shows the
service's own message ("Invalid credentials", a missing profile, and so on).

The same sign-in is available without the window:

    horizon-launcher account sign-in-third-party --service littleskin --username NAME

`--password` is prompted for when it is omitted. MCP clients call
`account_sign_in_third_party` (aliases `account_sign_in_yggdrasil` and
`account_sign_in_thirdparty`). `account list` shows each account's kind, and its JSON and the
MCP `account_list` also give the service URL; never tokens.

## The account's skin and cape in the launcher

The launcher shows the skin and cape the service gives the account, so a third-party sign-in looks
like the player in-game:

- the top bar's account chip draws the playing account's face (from its skin) instead of the
  generic user icon;
- Settings → Account draws each signed-in account's face on its row, with a **Skin…** button;
- **Skin…** opens a read-only panel with the front of the skin and the cape, the service they come
  from, and **Refresh** to download them again. The service manages them: the panel has no file
  chooser. Every Play re-reads the profile from the service, so a skin changed there arrives with
  the next launch (or the next sign-in).

The launcher downloads the pictures its profile names (`Account.skin` and `Account.cape`, from the
signed `textures` property) into `skins/accounts/` in its data folder, as `<key>.png` and
`<key>.cape.png`; `<key>` is the UUID for a Microsoft account and `<uuid>-<sha1(service)>` for a
third-party one, so two services may use the same UUID. Downloads check the bytes as PNGs of a
skin's or cape's size. LittleSkin also serves HD pictures (a 128×128 skin, a 1024×512 cape, for
example): the launcher accepts the 64×64 or 64×32 skin layout and the 64×32 cape layout at any
whole multiple, keeps the original file, and scales it down for the preview. The game scales HD
skins to the 64×64 layout but keeps an HD cape at its own resolution (up to 1024×512) before
drawing it. A failed download keeps the last picture (a service briefly down does not make the
face vanish); a profile that no longer names a skin or cape removes its file. The game never reads
these files: it gets the textures in its session file (native) or through authlib-injector (Java
instances), exactly as described below.

## The native client

The launcher writes the third-party session in the game's private session file with
`"user_type": "yggdrasil"`, the service URL, the client token and the profile's textures. A game
build that reads this format:

- joins online-mode servers through `<service>/sessionserver/session/minecraft/join`, with the
  access token, selected profile and client token, instead of Mojang's discovery document;
- accepts skin and cape URLs from the service's `skinDomains` as well as `textures.minecraft.net`;
- uses the textures in the session directly for the player's own skin and cape, and the textures
  the server sends in player-info packets for everyone else.

So a LittleSkin or Ely.by account joins third-party servers under its own name and skin, exactly
as it would in a launcher that uses authlib-injector. Microsoft sessions keep `"user_type": "msa"`
and the Microsoft discovery flow.

Upstream Horizon `26.3` (the game shipped alongside launcher 0.2.110) accepts only `msa` sessions
in `crates/horizon-client-render/src/auth.rs` and has no Yggdrasil join flow. This fork therefore
ships the patched game build bundled with its launcher:

- The launcher looks for a `horizon-client/` folder beside itself containing `horizon-client`,
  `horizon-ctl`, `horizon-prepare`, `horizon-server`, `horizon-wasm-std.wasm` and the zero-length
  `.installed` completion marker. It uses that bundled game for native Play, server setup and its
  companion programs while the selected installed version still supplies the prepared resources.
  A packaged fork launcher refuses to fall back to an unpatched installed game if its bundle is
  missing or incomplete.
- Linux `horizon-linux-x86_64.tar.gz` extracts to `horizon-linux-x86_64/` with `horizon-launcher`
  beside `horizon-client/`, and the AppImage places the same folder under `usr/bin/horizon-client`
  beside the launcher. Windows `horizon-windows-x64.zip` has `horizon-launcher.exe` beside the
  same folder (including Microsoft's `dxcompiler.dll` and its licence files); the setup archive
  `horizon-launcher-setup-windows-x64.zip` holds `horizon-launcher-setup.exe` beside
  `horizon-client/`, which the installer copies and validates. Every archive carries `LICENSE`,
  `LICENSES/`, `THIRD_PARTY_NOTICES.md` and `PLAY.txt`; the AppImage keeps them in
  `usr/share/doc/horizon`, and the macOS `Horizon.app` in `Contents/Resources/`.
- `HORIZON_GAME_BIN=/path/to/patched/horizon-client` still explicitly overrides the game binary
  (for a legacy or locally built patched client) while keeping the selected version's prepared
  resources; Play in the window and `horizon-launcher play` both honour it. An imported build
  (**Import a game build…**, `horizon-launcher import-build`) works too without the environment
  variable. Singleplayer and LAN play do not need the session server; online-mode servers need a
  game build with the Yggdrasil join.
- This fork does not replace itself: upstream launcher self-update is disabled in the launcher,
  so an upstream launcher or Nightly update cannot silently restore an unpatched game binary.
  Instead, a packaged fork launcher updates only its bundled `horizon-client/` from the fork's
  latest GitHub Release (`CECHAMO81/horizon`), whose tag must start with `third-party-`.
  `horizon-launcher update --check` (and its `--json` output) reports whether a newer fork
  release exists; `horizon-launcher update` downloads the fixed platform package
  (`horizon-linux-x86_64.tar.gz` on Linux x86_64, `horizon-windows-x64.zip` on Windows x64),
  verifies its SHA-256 against the release's `SHA256SUMS`, refuses an incomplete bundle, and
  swaps in only `horizon-client/` with rollback on failure. A failed check, download or
  checksum leaves the existing bundle untouched. The installed release is recorded in
  `third-party-release.json` in the launcher's data folder, outside the bundle. An AppImage
  refuses in-place bundle replacement (its mounted `horizon-client/` is read-only): download a
  newer AppImage from the fork's releases instead.

The fork's releases are built and published by `.github/workflows/third-party.yml`, which runs
weekly (Saturdays at 12:00 UTC) and on manual dispatch. It fetches upstream `main` and rebases
`third-party` onto it: a conflicted rebase is aborted without pushing, fails the run and lists
the conflicting files in the step summary. A scheduled run with no new upstream commits skips
the build; otherwise it builds on GitHub-hosted Linux x86_64 and Windows x64 runners and
publishes the GitHub Release `third-party-YYYY-MM-DD-<short_sha>` with
`horizon-linux-x86_64.tar.gz`, `horizon-launcher-linux-x86_64.AppImage`,
`horizon-windows-x64.zip`, `horizon-launcher-setup-windows-x64.zip`, `horizon-source.tar.gz`
(the LGPL-3.0 corresponding source of the built binaries) and `SHA256SUMS`. The release notes
name the fork commit and upstream base commit and include the SHA-256 hashes. You can also
build locally:

    cargo build --release --locked -p horizon-official --bin horizon-official \
      -p horizon-ctl --bin horizon-ctl -p horizon-prepare --bin horizon-prepare \
      -p horizon-server --bin horizon-server
    cargo run --locked -p cargo-horizon-mod -- wasm-std wasm-std/horizon-wasm-std.wasm
    (cd launcher && cargo build --release --locked)

then stage `horizon-client/` (renaming `horizon-official` to `horizon-client`, adding the wasm
standard library and an empty `.installed`) beside the launcher binary. Local builds from a Cargo
target tree may fall back to an installed version's game when no bundle is staged; packaged fork
builds never do. The macOS packaging script (`packaging/macos/package.sh`) accepts the same bundle
and wraps it in a nested signed `Horizon.app`.

## Minecraft: Java Edition instances

A Java instance uses the selected account even when it is a third-party account. The launcher
passes the account's access token and profile in the game's command line, with
`--userType mojang` (Microsoft accounts use `msa`), and adds authlib-injector to the JVM:

    -javaagent:<data>/authlib-injector/authlib-injector.jar=<service>
    -Dauthlibinjector.side=client

The jar is not bundled. The first third-party Java launch downloads the latest build from
`https://authlib-injector.yushi.moe/artifact/latest.json`, checks the SHA-256 that file publishes,
and caches the jar and its checksum under `authlib-injector/` in the launcher's data folder.
Later launches reuse the cached jar after checking its SHA-256 again; a mismatch downloads it
again. The download goes through the launcher's proxy setting like its other downloads.

authlib-injector then redirects the game's authlib to the service, so the game can join servers
that use that service, with the account's name and skin. The service's server list and the game's
own online-mode checks are the service's responsibility, as with any authlib-injector launcher.
Java instances do not use the Horizon game binary and are unaffected by the native-client
limitation above.

## Downloading Minecraft

The owner gate treats a signed-in third-party account as playable: it has no separate ownership
check, so it can download and prepare Minecraft: Java Edition from Mojang, just like a Microsoft
account that owns the game. With the service unreachable, a third-party account that was signed in
keeps its last answer, so it still counts as playable and may still download; the download itself
needs Mojang's servers anyway.

## Security notes

- Passwords are never stored. Only the service's tokens and profile data go to the keychain.
- Tokens never appear in logs, errors, CLI output or MCP results.
- The service URL is user input: the launcher only accepts `http://` or `https://` URLs, refuses
  credentials in the authority, and never sends the password anywhere but the service's own
  `/authserver/authenticate` endpoint.
- authlib-injector is a third-party, AGPL-3.0 project downloaded from its official artifact
  service; Horizon does not modify or redistribute it.
