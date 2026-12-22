<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/omega-horizontal-on-dark.svg">
  <img src="docs/assets/omega-horizontal.svg" alt="Omega" width="300">
</picture>

### Seu Windows, mais leve.

Personalização e desempenho para o Windows 11, escritos quase todos em Rust: um dock vivo no lugar da barra de tarefas,
um motor que cuida da memória enquanto você usa o PC, um Modo Console para os jogos e um visual escuro e coeso, no azul do Omega.

<a href="https://github.com/azdro-ui/omega-win/releases/latest/download/omega-setup.exe"><img src="https://img.shields.io/badge/Baixar-omega--setup.exe-3884FC?style=for-the-badge&logo=windows11&logoColor=white" alt="Baixar omega-setup.exe" height="44"></a>

[Documentação completa](https://azdro-ui.github.io/omega-win/) ·
[Versões](https://github.com/azdro-ui/omega-win/releases) ·
[Registro técnico](docs/TECNICO.md)

</div>

---

## O que vem nele

Cada parte é opcional, roda em segundo plano sem janela e tem um caminho de volta.

| Componente | O que faz | Admin |
|---|---|:-:|
| **Dock** | Uma pílula no lugar da barra de tarefas, com desfoque real, ícones que crescem sob o cursor e física de mola. Apps, música tocando, rede, som, brilho, unidades, relógio, prateleira de arquivos, Lixeira e anéis de bateria dos seus fones e mouses. Arraste qualquer item para mudar de lugar. | não |
| **Motor de memória** | Comprime a memória dos apps parados e libera RAM para o que você está usando, com oito políticas independentes (P1 a P8). Traz o painel ao vivo e guarda os Ajustes do dock. | não |
| **Claude no dock** | O mascote do Claude Code encena no dock o que o Claude está fazendo: lendo, editando, executando, pensando, esperando por você. | não |
| **Camada da placa de vídeo** | Acompanha a GPU NVIDIA nos jogos e aplica ajustes no driver por interfaces oficiais, com backup e reversão. | sim |
| **Modo Console** | Com um jogo na frente, congela os apps de fundo escolhidos e pausa serviços que causam travadas. Tudo volta ao sair do jogo. | sim |
| **Visual do Windows** | Modo escuro com o destaque azul; Explorer, Iniciar, Notificações e Configurações redesenhados; cantos, animações e menus de contexto novos, pelo Windhawk e pelo Nilesoft Shell. | sim |

Leve de verdade: são programas nativos, sem navegador embutido. Parados, ficam perto de 0% de CPU e ocupam poucas
dezenas de MB cada.

## Instalar

**Requisitos:** Windows 11 (64 bits). Opcionais: uma placa NVIDIA, para a camada da placa de vídeo, e o Claude Code,
para o Claude no dock.

1. Baixe o [`omega-setup.exe`](https://github.com/azdro-ui/omega-win/releases/latest/download/omega-setup.exe), um arquivo só, de cerca de 9 MB.
2. Abra. O Omeguinha, o mascote, conduz tudo numa janela com a identidade do Omega.
3. Escolha entre **O Omega completo** e **Só o deck** (veja abaixo).
4. Em **Do seu jeito**, monte o dock: uma prévia ao vivo acompanha cada mudança (passe o mouse nela para sentir a lupa).
   Lupa, o que aparece no dock (Música, Claude, Baterias, Brilho, Pen drives, Captura, Área de trabalho), prévias das
   janelas, sair da frente sobre janelas maximizadas, a tecla Windows abrindo o menu do Omega no deck, pendências,
   mensagens não lidas e bateria baixa. No Omega completo, também: Windows leve nos jogos, Omega Turbo (experimental,
   começa desligado) e Modo Omega.
5. No Omega completo, escolha os componentes. Os que funcionam no seu PC já vêm marcados.
6. Se escolheu algum componente de administrador, o Windows pergunta **uma vez só**.
7. A instalação mostra uma barra contínua com a porcentagem e cada etapa com o próprio progresso. No fim, o que foi
   instalado aparece em cartões, e “Abrir a personalização” leva direto ao painel.

**Só o deck**: só o dock entra no lugar da barra de tarefas, mais o Claude no dock se o Claude Code estiver no PC. Sem
motor de memória, Modo Console, camada da placa de vídeo nem Visual do Windows; o Omega Turbo, o modo desempenho nos jogos
e a pílula do Modo Omega ficam desligados. Os Ajustes do dock mostram só Dock e Baterias (o dock grava direto em
`~/.omega/settings.json`) e explicam como ter o resto: rodar o instalador de novo e escolher o Omega completo. Como as
atualizações automáticas vêm do motor de memória, **essa instalação não se atualiza sozinha**: rodar um instalador mais
novo a atualiza.

O que não vem dentro do instalador é baixado das fontes oficiais, com as licenças delas: **Windhawk** e **Nilesoft Shell**
pelo `winget` (só com o Visual do Windows).
Tudo fica em `%USERPROFILE%\.omega` (o programa instalado e os backups em `%USERPROFILE%\.omega\app`), e o Omega-Win
aparece em **Configurações → Aplicativos → Aplicativos instalados**.

> Quer ver antes? `omega-setup.exe --demo` mostra a experiência inteira sem instalar nada.

## Ajustar

Logo do Windows no dock → engrenagem (ou botão direito no logo → **Personalizar o Omega…**) abre os Ajustes dentro do próprio dock, com os
perfis de um clique ("Jogo muito", "Um pouco de tudo", "Não jogo") e as seções Dock, Baterias, Memória, Modo Console, Jogos e desempenho, Áudio, Notificações e Sobre e restaurar. Os ajustes técnicos ficam em "Mostrar opções avançadas".
Tudo salva sozinho e vale na hora. O painel ao vivo do motor de memória fica em `http://127.0.0.1:47820/`.

## Atualizações automáticas

O motor de memória procura versões novas neste repositório quando inicia e a cada 6 horas. Quando encontra uma, mostra
uma notificação, baixa o `omega-setup.exe` e roda `omega-setup.exe --update` em silêncio, reinstalando só os componentes
que você já tem. As partes de administrador só pedem permissão de novo quando realmente mudaram. Uma notificação confirma
a versão nova. Para desligar ou procurar agora: painel → **Sobre e restaurar** → **Atualizar automaticamente** /
**Verificar agora**. Numa instalação **Só o deck**, sem o motor de memória, isso não acontece: para atualizar, rode um
`omega-setup.exe` mais novo.

## Desinstalar

Por **Configurações → Aplicativos instalados → Omega-Win**, ou no painel → **Sobre e restaurar → Desinstalar…**.
O Omeguinha se despede e você escolhe se quer também:

- **Remover também as ferramentas**: Windhawk e Nilesoft Shell (e o Rusty Files, se uma versão antiga do Omega o instalou);
- **Apagar minhas preferências**: a pasta `~/.omega`.

O dock sai, a barra de tarefas do Windows volta, e a memória, a placa de vídeo e o visual voltam ao que eram antes do
Omega, a partir dos backups tirados na instalação. Sem o desinstalador, `scripts\uninstall.ps1` desfaz tudo (1 UAC).

## Privacidade

Tudo roda no seu computador. Nada do que o Omega mede ou aprende sai dele. Os painéis respondem só em `127.0.0.1` e
exigem um token novo a cada início, então nenhum site aberto no navegador consegue mexer nas suas configurações. Cada
otimização tem a sua chave e um caminho de volta, e nada muda sem backup antes.

## Compilar a partir do código

Tudo usa o Rust com o toolchain GNU do `rustup` (não precisa do Visual Studio). Compile as partes e, por último, o
instalador, que embute as outras:

```powershell
.\dock\build.ps1          # omega-dock.exe + testes
.\ram\core\build.ps1      # omega-ram.exe + autoteste
.\gpu\core\build.ps1      # omega-gpu.exe + autoteste
.\setup\build.ps1         # setup\bin\omega-setup.exe, com tudo dentro

.\setup\bin\omega-setup.exe --demo               # a experiência inteira, nada é instalado
.\setup\bin\omega-setup.exe --demo --uninstall   # o desinstalador, nada é removido
.\setup\bin\omega-setup.exe --demo --port 47830  # sem janela: abra http://127.0.0.1:47830/
```

Cada envio para `main` gera uma versão pelo GitHub Actions (`1.0.<número do build>`); envios que só mudam `docs/` ou
arquivos `.md` não publicam. A estrutura do repositório e os detalhes estão na
[documentação](https://azdro-ui.github.io/omega-win/#dev) e no [registro técnico](docs/TECNICO.md).

## Créditos

- [Windhawk](https://windhawk.net), da Ramen Software, e os [mods do Windhawk](https://github.com/ramensoftware/windhawk-mods)
  de m417z, crazyboyybs, Lockframe e incconutwo, cada um com a licença indicada no código-fonte.
- [Nilesoft Shell](https://nilesoft.org), para os menus de contexto.
- [PresentMon](https://github.com/GameTechDev/PresentMon), da Intel (MIT), para medir os quadros nos jogos.
- O systray-util do [Zebar](https://github.com/glzr-io/zebar) (MIT), adaptado para os ícones da bandeja.
- [redragon-mouse-linux](https://github.com/rajchauhan28/redragon-mouse-linux) (MIT), pelo protocolo de bateria dos receptores 2.4G.
- NVML e [NVAPI](https://github.com/NVIDIA/nvapi), da NVIDIA.
- [Pinyon Script](fonts/OFL-pinyon.txt) (SIL OFL), a fonte opcional do Bloco de Notas.

Windows é marca da Microsoft, NVIDIA e G-Sync são marcas da NVIDIA, e Claude e Claude Code são marcas da Anthropic.
O Omega-Win é um projeto independente, sem vínculo com essas empresas.
