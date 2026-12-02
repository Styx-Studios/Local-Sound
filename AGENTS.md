# AGENTS.md — Local Sound

Estação de trabalho de áudio multipista (faixas de áudio e MIDI, mixer, plugins embutidos, partitura),
Rust puro + egui forkado. É a porta do SoundCraft v0.17.0 para a suíte Local: a base e as
divergências estão em `UPSTREAM-SYNC.md`.

## Regras
- **Dependências:** toda dep que entra/sai/atualiza exige `Cargo.lock` commitado +
  linha no inventário do repo `Anon5T4R/local-deps` (regra completa em
  `local-deps/WORKFLOW.md`). PR sem isso não mergea.
- **Sem fontes git:** nenhuma dependência pode apontar para `git+` (o CI valida; vale para
  `Cargo.lock` da raiz e o de `libs/craft-libs`). Tudo vem do crates.io (pinado pelo lock) ou de
  `libs/` (vendored).
- **egui/winit/craft-libs do fork vendored**, nunca do crates.io; nunca `lab-ui`.
- **craft-update tem fonte única** (`Anon5T4R/local-libs`): a cópia em `libs/craft-libs/crates/update`
  é espelho — mudança se faz na fonte e replica com `scripts/sync.ps1 -Mode push`.
- **Never-crash:** nada de `unwrap`/`expect`/`panic!`/`unreachable!`/`todo!` fora de testes (o clippy
  barra), `unsafe` proibido. Toda entrada (caminho, arquivo, argumento) é hostil até prova em
  contrário.
- **Commit:** mensagem em português, sem Co-Authored-By (o idioma é o do repo: os apps da suíte).
- **Release:** `cargo xtask version set X.Y.Z` **antes** de toda tag (o binário é quem reporta a versão
  ao updater) → tag `vX.Y.Z` → o Actions builda e publica. Mínimo local.
- **Disco:** no workspace do João vale a política de `target/` do dev-notes (`MEMORY.md` §4 — limpa o que
  está frio ou feito, mantém durante iteração ativa); fora dele, `cargo clean` ao terminar. Builds pesados são do CI.

## Estrutura
- `apps/localsound` — o app: `main.rs` (args, ícone, janela), `app.rs` (barra de menus, About com
  update, página), `i18n.rs`, `pickers.rs`, `fonts.rs`, `suite_entry.rs` (entrada do app no catálogo),
  `build.rs` (ícone/VERSIONINFO, catálogos i18n, fontes)
- `crates/` — as crates do app (`localsound-<nome>`), em camadas conferidas pelo `cargo xtask layers`
  (nada de L0 a L5 depende de egui, eframe, winit ou rfd; a UI é a L6):
  L0 `time` (amostras, tempo, compassos, grade) e `midi`; L1 `audio-io` (formatos de áudio, picos de
  forma de onda) e `dsp` (plugins embutidos, FFT, medidores); L2 `model` (o documento da sessão);
  L3 `mix` (motor de mixagem); L4 `engine` (registro de comandos, undo, edição, import/export,
  bounce) e `playback` (I/O de dispositivo de áudio); L5 `automation` (servidor MCP e canal de
  controle); L6 `ui-egui` (a UI) e o app.
  Comandos em `crates/engine/src/cmd/*` (id, rótulo, menu, atalho, doc dos parâmetros, `enabled`,
  `run`), um módulo por área do menu com seu `specs()` em `cmd.rs`. Menus, atalhos, CLI, canal de
  controle e MCP despacham os mesmos ids; os painéis agem por `engine.execute(id, params)`.
  A tabela de camadas vive em `xtask/src/layers.rs` (`TABLE`).
- `libs/` — forks vendored: `craft-libs` (com `crates/update` espelhado do `local-libs`),
  `egui` 6d518fc, `winit` a517b38, `winprint.rs`, `rustls-rustcrypto`
- `assets/` — `app-icon/` (placeholder!), `craft-fonts/` vendored (build input `CRAFT_FONTS_DIR`),
  `ATTRIBUTION.md`
- `i18n/locales/` — catálogos TSV `context⇥fonte EN⇥tradução`, embutidos pelo `build.rs`
- `packaging/` — Windows (WiX/MSI), Linux (AppImage/deb/rpm/tar), Arch (PKGBUILD), minisign
- `scripts/` — `nascer-app.ps1` (renomeação paramétrica do molde)
- `xtask/` — `ci`, `fmt`, `assets`, `layers`, `version`, `ico`
- `scripts/check-mirror.sh` — confere as crates e os assets (`craft-fonts`) espelhados do `local-libs` contra a fonte (CI e `xtask ci`)

## Fora desta versão (ROADMAP)

- **Plugins de terceiros (CLAP, VST3, Audio Units):** as crates de host não foram portadas (FFI com
  código de terceiros). Uma sessão continua guardando esses inserts e instrumentos pelo id
  (`clap:`, `vst3:`, `au:`; `localsound_mix::instances::THIRD_PARTY_PREFIXES`), mas nenhum deles
  resolve para plugin: ficam fora do caminho do sinal e os comandos do mixer recusam o id.
- **Faixa de vídeo:** sem importar filme nem decodificar imagem (`craft-media`/`craft-video` fora).
  O modelo mantém `Session::videos` para o formato continuar compatível.
- **Web (wasm32) e ASIO** (baixa o SDK da Steinberg): fora.

## Build
```
cargo build --locked          # debug
cargo test --locked           # as fontes vendored entram sempre (.cargo/config.toml), igual ao CI
cargo xtask ci                # o gate local: o mesmo que o CI (fmt, clippy, build, assets, layers,
                              # testes, cargo-deny, espelhos do local-libs)
packaging/windows/package.ps1 # MSI + portable (Windows)
packaging/linux/package.sh    # AppImage/deb/rpm/tar (Linux)
```

## Assets
- Nenhum asset de produto proprietário (Adobe e afins). Só trabalho próprio, domínio público/CC0,
  CC-BY com atribuição, OFL ou permissivo (MIT/Apache).
- Todo asset tem linha em `assets/ATTRIBUTION.md` no mesmo commit (`cargo xtask assets` valida;
  `libs/` é árvore vendored e carrega a atribuição de origem).
- Fontes fora do que o egui embute vivem no craft-fonts (vendored em `assets/craft-fonts`).

## Upstream e a pasta `C:\Dev\storytold`

Menções a `storytold/*` em código, comentários, docs e atribuições (NOTICE/ATTRIBUTION) são
referência histórica e obrigação de licença. **Nada** é lido de `C:\Dev\storytold` em build, teste
ou release: tudo vem do próprio repo (crates.io pinado pelo lock + `libs/`/`assets/craft-fonts`
vendored). Essa pasta existe somente como referência local para a skill `sync-upstream`.
