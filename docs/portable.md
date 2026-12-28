# Building portable releases

Players can download ready-to-run builds from [GitHub Releases](https://github.com/EmilianekIce/ICE-Wing/releases/latest). This guide explains how to build, test and publish the Windows and Linux executables. Run all commands from the repository root.

## Prepare the build

Use the same source revision, `Cargo.lock` and pack directory on both platforms. The application version comes from `workspace.package.version` in `Cargo.toml`. Bump it before each release and update the lockfile. Track the network protocol, save format and card data versions separately.

### Requirements

- **Compilation** requires the Rust toolchain specified in [rust-toolchain.toml](../rust-toolchain.toml) and the system dependencies for Bevy.
- **Packaging** requires Python 3.10 or later. Install Pillow to check image metadata.
- **Dependency notices** require Python 3.11 or later, fontTools and ripgrep.
- **Signing** requires Python 3.11 or later and `cryptography` 40 or later.

Players do not need Python.

### Prepare the pack and license notices

Start with a complete [asset pack](pack-format.md) in `pack`. If you already have a portable release, you can reuse its extracted `pack` directory under `bundles/<id>` in your profile. Review the [asset sources and redistribution rights](third-party-assets.md) before distributing a build.

```sh
cargo run --locked -p icewing-pack -- check-pack pack
python docs/scripts/clean-pack.py pack scratch/release-pack
cargo run --locked -p icewing-pack -- check-pack scratch/release-pack
```

The cleanup script creates a separate copy and verifies that removing metadata leaves the image pixels unchanged.

After fetching dependencies for Windows, Linux and wasm32-unknown-unknown, run `python docs/scripts/rust-licenses.py`. Use `--rust-notices` when packaging each executable to include the generated license notices from `scratch/Rust-dependencies.txt`.

Review new assets, license files and build outputs for private information, including local paths embedded in native code. Use `--remap-path-prefix` for the working directories, toolchain paths and user profile when compiling release builds.

## Build and package the executables

The commands below enable `self-update`. Omit this feature from custom builds if you do not want them to update from official ICE-Wing releases.

A regular build without the `portable` feature looks for a separate `pack` directory. For a `portable` build, append the archive to the executable with the packaging script before launching it, or supply `--pack` at launch.

### Windows x64, PowerShell

```powershell
Remove-Item Env:ICEWING_SFX_DIR -ErrorAction SilentlyContinue
$env:CARGO_PROFILE_RELEASE_STRIP = "symbols"
$env:CARGO_PROFILE_RELEASE_OPT_LEVEL = "2"
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/build/user --remap-path-prefix=$PWD=/build/src"
cargo rustc --locked --release -p icewing-app --features portable,self-update --bin icewing -- -C target-feature=+crt-static -C link-arg=/NODEFAULTLIB:MSVCRT
python docs/scripts/portable.py target/release/icewing.exe scratch/release-pack dist/ICE-Wing-windows-x86_64.exe --rust-notices scratch/Rust-dependencies.txt
```

If any paths contain spaces, use `CARGO_ENCODED_RUSTFLAGS` with ASCII character 31 as the separator. Include the Cargo and Rustup directories in the path mappings if they are outside the user profile. The linker flags above statically link the Visual C++ runtime.

### Linux x86-64

```sh
unset ICEWING_SFX_DIR
export CARGO_PROFILE_RELEASE_STRIP=symbols
export CARGO_PROFILE_RELEASE_OPT_LEVEL=2
export RUSTFLAGS="--remap-path-prefix=$HOME=/build/user --remap-path-prefix=$PWD=/build/src"
cargo build --locked --release -p icewing-app --features portable,self-update
python3 docs/scripts/portable.py target/release/icewing scratch/release-pack dist/ICE-Wing-linux-x86_64 --rust-notices scratch/Rust-dependencies.txt
```

The Linux build requires a Vulkan driver and system libraries for the desktop, audio and input devices. On X11, check that `libxkbcommon-x11.so.0` is available. If you copy the file through Windows, restore the execute permission with `chmod +x`.

On a normal launch with the default profile, the portable build creates a per-user menu entry and icon. Wayland matches the window to this entry by its application ID. X11 also receives the icon directly. After moving the executable, open it once from its new location to update the launcher. Edited launchers and existing icons are preserved. Scripts, observer processes, previous-version backups and launches with `--data-dir` skip registration.

To remove the launcher and icon, delete these two files under `$XDG_DATA_HOME` (usually `~/.local/share`).

- `applications/io.github.EmilianekIce.ICEWing.desktop`
- `icons/hicolor/256x256/apps/io.github.EmilianekIce.ICEWing.png`

## Test and publish a release

The packaging script appends the manifest, game data, media, YASB snapshot and licenses to the executable and verifies the CRC checksums. It refuses to overwrite an existing output file. Keep keys, profiles, invitation codes and saved games out of the data directory.

### Test both builds

Test each executable with a fresh profile. On Windows, use the following command.

```powershell
./dist/ICE-Wing-windows-x86_64.exe --offline --data-dir scratch/portable-check --script docs/scripts/uip-click-r2.ron --screenshot scratch/portable-check.png --size 1280x720 --exit-after 60
```

On Linux, replace the executable path with `./dist/ICE-Wing-linux-x86_64`. Follow the [playtest guide](playtest.md) to check connectivity.

### Sign and publish

1. Confirm that both executables passed testing and came from the same commit. Put them together in `dist` using the filenames shown above.
2. On the publisher's computer, run `python docs/scripts/sign-release.py --dir dist`. The script checks the pack identifiers and public key, then writes the signed manifest to `dist/update.json`.
3. Tag the tested commit as `vX.Y.Z`, where `X.Y.Z` matches the Cargo version. Push the commit and tag to GitHub. Write the release notes in `scratch/notes.md`.
4. With a clean checkout and an authenticated GitHub CLI session, run `python docs/scripts/publish-release.py --dir dist --publish scratch/notes.md`. The script creates a draft and publishes it as **Latest** only after verifying the checksums of the uploaded files. Without `--publish`, it only verifies the local signature and files.
5. Run each executable with `--check-update`. This downloads only the manifest from GitHub Releases. Confirm that the program reports the current version. On Windows, redirect the command's output to read the result.

### Protect the signing key

The publisher keeps the private key outside the repository. Windows DPAPI protects it under the publisher's account. Securely back up the publisher's profile and DPAPI recovery data together. Copying the encrypted file alone to another account is insufficient to recover the key.

The application contains only the [public key](../crates/icewing-update/src/release-key.hex). Use `--init` only for a new, independent project that has configured its own release URL and has no key pair yet.

## How updates work

The application fetches a small manifest over HTTPS and verifies its Ed25519 signature before using its contents. It accepts only a newer stable release for the current platform. It constructs the download URL from the version and a fixed filename.

ICE-Wing checks for an application update before starting or resuming a match. Commands such as `--host`, `--join` and `--load` also wait. If a new version is available, keep the application open while the progress dialog is visible. A failed check or download lets you play on the existing version. Use `--offline` to skip both update checks. Card data updates run independently and do not restart the game.

The updater downloads the new executable alongside the running one and checks its size and SHA-256 digest against the signed manifest. It then backs up the previous version in a separate directory and replaces the executable. It will not overwrite an existing backup with the same name. After a successful installation, ICE-Wing automatically launches the replacement with the same arguments and profile and closes the old window. If the operating system cannot start the replacement, choose **Quit ICE-Wing** and reopen the installed executable. The old window cannot start a match once the update is installed.

To replay an older match, start the previous version with `--offline`. Each distinct bundle has its own `bundles/<id>` directory. If the assets become corrupted, close all ICE-Wing windows. Move only the affected subdirectory of `bundles` to a location outside the profile. The next launch restores the assets.
