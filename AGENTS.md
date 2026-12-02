# AGENTS.md — Local Sound

Estação de trabalho de áudio multipista (faixas de áudio e MIDI, mixer, plugins embutidos, partitura),
Rust puro + egui forkado. É a porta do SoundCraft v0.17.0 para a suíte Local: a base e as
divergências estão em `UPSTREAM-SYNC.md`.

## Regras
- **Dependências:** toda dep que entra/sai/atualiza exige `Cargo.lock` commitado +
  linha no inventário do repo `Styx-Studios/local-deps` (regra completa em
  `local-deps/WORKFLOW.md`). PR sem isso não mergea.
- **Sem fontes git:** nenhuma dependência pode apontar para `git+` (o CI valida; vale para
  `Cargo.lock` da raiz e o de `libs/craft-libs`). Tudo vem do crates.io (pinado pelo lock) ou de
  `libs/` (vendored).
- **egui/winit/craft-libs do fork vendored**, nunca do crates.io; nunca `lab-ui`.
- **craft-update tem fonte única** (`Styx-Studios/local-libs`): a cópia em `libs/craft-libs/crates/update`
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
- `apps/localsound` — o app: `main.rs` (argumentos de launch, janela, título, a faixa de título
  quando o desktop deixa a moldura para o app), `config.rs` (preferências `ui.json`), `env.rs`
  (variáveis `LOCALSOUND_*`, pasta de configuração), `logging.rs` (log em arquivo, com rotação),
  `control_server.rs` (canal JSON em `127.0.0.1`), `launch_args.rs`, `graphics.rs` (DirectX 12 no
  Windows), `native_menu.rs` (menu do macOS), `fonts.rs` (craft-fonts), `build.rs` (ícone/VERSIONINFO
  e fontes)
- `apps/localsound-cli` — `localsound-cli`: edição headless, conversão, bounce, servidor MCP
  (`mcp`), controle do app aberto (`--connect PORT`)
- `crates/` — as crates do app (`localsound-<nome>`), em camadas conferidas pelo `cargo xtask layers`
  (nada de L0 a L5 depende de egui, eframe, winit ou rfd; a UI é a L6):
  L0 `time` (amostras, tempo, compassos, grade) e `midi`; L1 `audio-io` (formatos de áudio, picos de
  forma de onda) e `dsp` (plugins embutidos, FFT, medidores); L2 `model` (o documento da sessão);
  L3 `mix` (motor de mixagem); L4 `engine` (registro de comandos, undo, edição, import/export,
  bounce), `score.rs` (partitura: MusicXML e SVG) e `playback` (I/O de dispositivo de áudio);
  L5 `automation` (servidor MCP e canal de controle); L6 `ui-egui` (janelas Edit e Mix, painéis,
  diálogos; `control.rs` é o protocolo do canal de controle).
  Comandos em `crates/engine/src/cmd/*` (id, rótulo, menu, atalho, doc dos parâmetros, `enabled`,
  `run`), um módulo por área do menu com seu `specs()` em `cmd.rs`; comandos só da UI em
  `crates/ui-egui/src/menus.rs` (`UI_COMMANDS`). Menus, atalhos, CLI, canal de controle e MCP
  despacham os mesmos ids; os painéis agem por `engine.execute(id, params)`.
  A tabela de camadas vive em `xtask/src/layers.rs` (`TABLE`).
- `contributors/` — créditos do projeto de origem, embutidos no Sobre pelo `build.rs` da UI
- `libs/` — forks vendored: `craft-libs` (com `crates/update` espelhado do `local-libs` e
  `crates/ui/src/combo.rs` trazido do upstream; ver `UPSTREAM-SYNC.md`), `egui` 6d518fc, `winit`
  a517b38, `winprint.rs`, `rustls-rustcrypto`
- `assets/` — `app-icon/` (mestres `localsound.svg` e `localsound-small.svg`; gerar com
  `packaging/icons.sh`), `craft-fonts/` vendored (build input `CRAFT_FONTS_DIR`), `ATTRIBUTION.md`
- `i18n/locales/` — catálogos TSV da suíte, **vazios**: a interface é só inglês nesta versão (primeiro
  item do `ROADMAP.md`)
- `packaging/` — Windows (WiX/MSI com associação de `.localsound`), Linux (AppImage/deb/rpm/tar,
  `mime.xml`), Arch (PKGBUILD), minisign. Os pacotes levam os dois binários.
- `scripts/` — `smoke.ps1` (roda o app real pelo canal de controle: abre a demo, toca, salva,
  reabre, tira print, sai; `-Exe <localsound.exe> -Out <pasta>`), `nascer-app.ps1` (do molde),
  `check-mirror.sh`
- `xtask/` — `ci`, `fmt`, `assets`, `layers`, `version`, `ico`

## Fora desta versão (ROADMAP)

- **Interface traduzida:** inglês só; os catálogos em `i18n/` estão vazios até o texto da UI passar
  por eles.
- **Plugins de terceiros (CLAP, VST3, Audio Units):** as crates de host não foram portadas (FFI com
  código de terceiros). Uma sessão continua guardando esses inserts e instrumentos pelo id
  (`clap:`, `vst3:`, `au:`; `localsound_mix::instances::THIRD_PARTY_PREFIXES`), mas nenhum deles
  resolve para plugin: ficam fora do caminho do sinal, os comandos do mixer recusam o id e o bounce
  avisa (`unhosted_plugins`).
- **Faixa de vídeo:** sem importar filme nem decodificar imagem. O modelo mantém `Session::videos`
  e os comandos `video.*` que só movem clipes; a faixa mostra nome e duração.
- **Web (wasm32) e ASIO** (baixa o SDK da Steinberg): fora.
- **Formato:** id de formato lido do app de origem e nosso, gravado o nosso (`UPSTREAM-SYNC.md`).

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
