# Building & Packaging

## Build from source (with man pages)

Requires Rust (`cargo`) and `pandoc` (for man pages):

```bash
git clone https://github.com/Fohlen/llmutils.git
cd llmutils
make install
```

`make build` compiles the 9 plumbing utilities (`ltext`, `lthink`, `lmeta`, `lcalls`, `lmsg`, `lattach`, `lschema`, `ltools`, `lflags`) with `--no-default-features` (no HTTP/TLS dependencies) and the 4 transport utilities (`lmodels`, `lchat`, `lembed`, `ldecide`) with the `http` feature.

Override the install location with `PREFIX` or `DESTDIR`:

```bash
make PREFIX="$HOME/.local" install
```

## Plumbing-only build (zero HTTP/TLS deps)

```bash
cargo build --release --no-default-features --bins
```

## Man pages

Man page sources live in `man/*.1.md` and compile to roff via Pandoc:

```bash
./scripts/build-man.sh
```

## Debian / Ubuntu (`.deb`)

```bash
cargo install cargo-deb
make build man
cargo deb --no-build
sudo dpkg -i target/debian/llmutils_*.deb
```
