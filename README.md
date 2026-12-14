# VoxBuffer

Software desktop leve para **Windows 10/11** focado em gravar reuniões presenciais usando apenas o microfone do notebook, combinando gravação contínua em buffer circular (estilo highlight de jogos), gravação contínua contígua ao buffer e bloco de notas integrado com timestamps clicáveis.

## Arquitetura & Stack

- **Shell Desktop & Áudio (`Tauri v2 + Rust + WASAPI/cpal`)**:
  - Usa o **Microsoft Edge WebView2** nativo do Windows (sem embutir Chromium), resultando em instalador compacto (~6–10 MB) e baixo consumo de memória.
  - **`crates/voxbuffer-core`**: biblioteca pura em Rust contendo:
    - `AudioRingBuffer`: buffer circular contínuo pré-alocado para PCM 16-bit mono (~27,5 MiB para 5 min em 48 kHz) com relógio monotônico por amostra e redimensionamento não destrutivo.
    - `AudioProcessor`: downmix mono, filtro passa-alta biquad de 80 Hz (reduz ruído de mesa/ar-condicionado), ganho digital (`-12 dB` a `+30 dB`) e *soft-knee limiter* contra clipagem.
    - `StreamingWavWriter`: gravação WAV PCM 16-bit com atualização periódica do cabeçalho RIFF a cada ~2 segundos (proteção contra queda de energia) e geração de picos para waveform.
    - `RecorderEngine`: máquina de estados (`Paused`, `Buffering`, `ContinuousRecording`) desacoplada do callback de áudio via canal `crossbeam-channel` sem bloqueios.
    - `range_stream`: streaming HTTP Byte-Range (`206 Partial Content`) via protocolo customizado `voxaudio://` para seek instantâneo em gravações longas.
  - **`src-tauri/`**: integração WASAPI via `cpal`, atalhos globais nativos via `tauri-plugin-global-shortcut`, bandeja do sistema (`tray-icon`) com minimização em segundo plano e diálogos nativos.
- **Interface (`React 19 + TypeScript + Vite + Vanilla CSS`)**:
  - Visualizador em tempo real, medidor VU em dBFS, player com scrubber de waveform, marcador visual de transição buffer→contínuo, bloco de notas sincronizado e gravador interativo de atalhos.

## Funcionalidades Principais

1. **Buffer Contínuo Configurável (1 a 60 minutos)**: mantém sempre os últimos X minutos do microfone em RAM.
2. **Duas Ações Principais**:
   - **Salvar Buffer (`Ctrl+Alt+B`)**: exporta um clipe WAV independente dos últimos X minutos sem interromper o buffer.
   - **Salvar e Continuar / Parar (`Ctrl+Alt+R`)**: salva o buffer atual e continua gravando em sequência contígua até você mandar parar.
3. **Bloco de Notas com Timestamps**: trava o instante exato assim que você começa a digitar (com ajuste `-5s` / `Agora`), converte automaticamente notas feitas durante o buffer para o tempo exato do arquivo salvo e permite clicar em qualquer `[MM:SS]` para ouvir o trecho correspondente.
4. **Controles de Microfone e Ganho**: escolha o dispositivo de entrada WASAPI e ajuste o ganho digital com proteção de *Soft Limiter* e filtro 80 Hz.
5. **Atalhos Globais Configuráveis**: personalize todos os comandos principais (`Salvar Buffer`, `Salvar e Continuar`, `Nota Rápida`, `Pausar Microfone`), mesmo com o app minimizado na bandeja do Windows.

## Desenvolvimento e Testes

```bash
# Instalar dependências frontend
npm install

# Rodar testes do núcleo Rust
cargo test --workspace

# Rodar testes e checagem TypeScript do frontend
npm test
npm run build

# Rodar app desktop em desenvolvimento (Windows/Linux com WebView2/WebKitGTK)
npx tauri dev
```

## Build para Windows

Em uma máquina Windows 10/11 com Node.js 20+, Rust (`stable-msvc`) e Visual Studio Build Tools (C++):

```powershell
.\build-windows.ps1
```

Ou diretamente via Tauri CLI:

```powershell
npx tauri build
```

Os instaladores nativos (`.exe` NSIS e `.msi`) serão gerados em `src-tauri/target/release/bundle/`.
