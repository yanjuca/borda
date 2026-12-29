<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/hero-dark.jpg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/hero-light.png" />
    <img alt="borda" src="docs/hero-dark.jpg" width="100%" />
  </picture>
</p>

<p align="center">
  <strong>Substituto nativo e minimalista para a barra de tarefas do Windows 10/11.</strong><br />
  Estética OLED puro, animações fluidas e integração nativa com Win32 / WinRT — construído com Tauri v2, Rust, React 19 e Motion.
</p>

<p align="center">
  <a href="https://github.com/yanjuca/borda/releases/latest"><strong>Baixar último release (Setup .exe / Portátil)</strong></a>
  &nbsp;·&nbsp;
  <a href="#recursos">Recursos</a>
  &nbsp;·&nbsp;
  <a href="#atalhos">Atalhos</a>
  &nbsp;·&nbsp;
  <a href="#wallpapers-oficiais">Wallpapers</a>
  &nbsp;·&nbsp;
  <a href="#desenvolvimento">Desenvolvimento</a>
</p>

---

## Recursos

- **Substituição real da taskbar do Windows**: supressão instantânea via `SetWinEventHook` + `ABS_AUTOHIDE` + reserva oficial de **Win32 AppBar**. Ao sair do Borda, a barra nativa é restaurada automaticamente.
- **Responsiva nos 4 lados da tela** (Base, Topo, Esquerda e Direita) em modo **Pílula flutuante** (com Intellihide) ou **Barra dockada**, com magnificação inercial de `750ms` e crescimento orgânico da barra.
- **Gestão inteligente de janelas**:
  - Clique direto em qualquer app aberto (inclusive agrupado) para trazê-lo imediatamente ao foreground.
  - Lista de janelas agrupadas exibida apenas no hover.
  - Fixar/desafixar, reordenar por drag-and-drop e indicador de atenção (`HSHELL_FLASH`).
- **Central de Controle soldada** com cantos côncavos invertidos:
  - Relógio hero em **Rubik** + data, usuário e uptime.
  - **Player de mídia nativo** (WinRT SMTC) com capa do álbum, faixa, artista e controles.
  - **Wi-Fi e Bluetooth** com inversão de alto contraste: clique no ícone para alternar o rádio via WinRT, ou no corpo do card para abrir detalhes inline.
  - **Volume** (com mixer por aplicativo e troca de dispositivo de saída via WASAPI) e **Brilho** (WMI / DDC-CI), ajustáveis também pelo **scroll do mouse**.
  - **Telemetria em linha única** (CPU, RAM, tráfego de rede e bateria).
  - **Proxy nativo da bandeja do sistema** (`Shell_TrayWnd` `WM_COPYDATA`) com suporte a clique esquerdo e menu de contexto direito nativo.
  - **Energia e sessão**: bloquear, suspender, reiniciar, desligar ou encerrar o Borda.
- **Calendário e Notificações**: calendário mensal limpo integrado ao `UserNotificationListener` do Windows.
- **Personalização completa via GUI**: janela dedicada para escolher presets de tema, cor de destaque, posição, modo, escala, magnificação, comportamento e gerenciar apps fixados.

## Atalhos

| Atalho | Ação |
| --- | --- |
| `Win + A` | Abrir / fechar Central de Controle |
| `Win + N` | Abrir / fechar Calendário e Notificações |
| `Win + 1` .. `Win + 9` | Focar ou abrir o app correspondente na barra |

> Os atalhos são interceptados em baixo nível (`WH_KEYBOARD_LL`) sem disparar launchers terceiros como o Raycast.

## Instalação

Baixe o instalador na página de [**Releases**](https://github.com/yanjuca/borda/releases/latest):

- **`Borda_x.x.x_x64-setup.exe`** *(Recomendado)* — instalador NSIS em PT-BR no perfil do usuário (sem exigir administrador).
- **`Borda_x.x.x_x64-portable.exe`** — executável portátil standalone, roda direto sem instalar.

## Wallpapers Oficiais

Criados para combinar com a estética do Borda — clique em qualquer prévia para abrir e baixar a versão original em alta resolução:

<table>
  <tr>
    <td align="center" width="50%">
      <a href="wallpapers/borda-wallpaper-dark.png">
        <img src="docs/wallpaper-dark-preview.jpg" alt="Borda Wallpaper Dark" width="100%" />
      </a>
      <br />
      <a href="wallpapers/borda-wallpaper-dark.png"><strong>Borda Dark (PNG Full-Res)</strong></a>
    </td>
    <td align="center" width="50%">
      <a href="wallpapers/borda-wallpaper-light.png">
        <img src="docs/wallpaper-light-preview.jpg" alt="Borda Wallpaper Light" width="100%" />
      </a>
      <br />
      <a href="wallpapers/borda-wallpaper-light.png"><strong>Borda Light (PNG Full-Res)</strong></a>
    </td>
  </tr>
</table>

## Desenvolvimento

### Pré-requisitos
- [Node.js](https://nodejs.org/) (v20+)
- [Rust](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc`) + Visual Studio Build Tools (C++)
- WebView2 Runtime (incluso no Windows 11)

### Comandos
```powershell
# Instalar dependências
npm install

# Rodar em modo desenvolvimento (hot-reload)
npm run tauri dev

# Compilar executável e instaladores de produção
npm run tauri build
```
