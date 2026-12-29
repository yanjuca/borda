# Borda

Substituto compacto, tátil e elástico para a barra de tarefas do Windows, construído com **Tauri v2 (Rust + React + TypeScript + Motion + Tailwind CSS)**.

## O que o Borda faz

- **Dois modos de ancoragem** (em qualquer um dos 4 lados: Topo, Base, Esquerda e Direita):
  - **Pílula Desacoplada (Dock):** ilha única compacta com **Intellihide (KDE Dodge)** — esconde ao maximizar janelas e reaparece com um leve atrito do mouse na borda.
  - **Barra Colada:** barra clássica de ponta a ponta reservando espaço na tela via **Win32 AppBar** (apps na esquerda, sistema na direita).
- **Substituição automática da taskbar do Windows:** oculta a barra nativa ao abrir e a restaura automaticamente ao fechar.
- **Tela cheia (Fullscreen):** oculta completamente em jogos e vídeos em tela cheia.
- **Apps & Janelas:** agrupados por aplicativo, hover tátil com magnificação suave em onda, drag-and-drop para reordenar pinados, clique direito (Fixar/Desafixar, Nova janela, Fechar) e lista minimalista elástica para apps com múltiplas janelas.
- **Menuzinhos próprios com expansão elástica (Dynamic Island / Raycast feel):**
  - **Ícones ocultos (System Tray)**
  - **Volume + Mixer por aplicativo + troca rápida de dispositivo de saída** (WASAPI/CoreAudio + scroll do mouse no ícone!)
  - **Rede** (Ethernet/Wi-Fi, IPv4, velocidade do link e tráfego ao vivo)
  - **Relógio compacto + Calendário mensal**
  - **Configurações rápidas** (salvas em `%APPDATA%\Borda\config.json`, incluindo **Iniciar com o Windows**).

## Rodando em outra máquina (Windows 10/11)

### Pré-requisitos
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/) (`x86_64-pc-windows-msvc`) + Visual Studio Build Tools (C++)
- WebView2 Runtime (já vem no Windows 11)

### Comandos
```powershell
# 1. Instalar dependências do frontend
npm install

# 2. Rodar em modo desenvolvimento (hot-reload)
npm run tauri dev

# 3. Gerar executável / instalador otimizado
npm run tauri build
```

> **Dica de segurança:** ao fechar o Borda pelo menu **Configurações → Sair** (ou botão direito na barra → **Sair do Borda**), a taskbar nativa do Windows é restaurada automaticamente.
