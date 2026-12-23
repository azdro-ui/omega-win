> **Registro técnico do Omega-Win**: as notas internas de desenvolvimento, na ordem em que foram escritas. Para o guia de uso, veja o [README](../README.md) ou o [site da documentação](https://azdro-ui.github.io/omega-win/).

# Omega-Win

Redesign do Windows 11 inspirado no board **Dynamic Widget** (Pinterest): cápsulas pretas que se transformam,
anéis de bateria, brilhos neon discretos, cantos contínuos, tipografia limpa — com o menta `#3DF2A0` como assinatura.

## O que muda

| Área | Como | Fonte |
|---|---|---|
| **Barra de tarefas** → dock flutuante em cápsula preta, bandeja em cápsula própria, indicadores menta, sem pesquisa/widgets | Windhawk · Windows 11 Taskbar Styler + Taskbar height (54 px) | `windhawk/omega-mods.json` |
| **Pílula da bandeja** (substitui a bandeja nativa, escondida pelo styler): setinha "^" com os ícones dos apps em segundo plano (painel acima da pílula), rede, volume (role para ajustar; o painel traz o volume de cada app e o microfone: `mix_ui.rs`), relógio e até 3 anéis de bateria; fica escondida e sobe com curva bezier quando o cursor entra na área quente (elipse no canto inferior direito); Rede/volume abrem as Configurações Rápidas (Win+A), o relógio abre Notificações (Win+N) | Zebar widget `tray` (provedores `systray`, `network`, `audio`) + agente `omega-battery.exe` (área quente, teclas) | `zebar/omega/tray.*`, `battery/` |
| **Modo desempenho** (jogo em tela cheia, jogo de Steam/Epic/Riot/Xbox/GOG/Ubisoft/EA aberto, ou Premiere, Photoshop, Illustrator, After Effects, Media Encoder, Lightroom, InDesign, DaVinci, Blender…): widgets sem shader/equalizador/transições, agente sem leitura de capa e baterias, Windows sem transparência, sem animações de janela, de conteúdo e de menus; volta ao normal 8 s depois de fechar. Valores originais salvos em `%LOCALAPPDATA%\Omega\perf-restore.txt` (restaurados mesmo se o agente morrer) | agente `omega-battery.exe` (`HeavyApps`, `GameDirs`) | `battery/OmegaBattery.cs` |
| **Dock**: fundo desfocado (WindhawkBlur, tinta preta 58%; sólido quando a transparência está desligada), ícones crescem sob o cursor com curva suave (estilo macOS), sem a caixinha de hover; partes vazias da barra deixam o clique passar | Windhawk · Taskbar Styler (`DockBackground`, `clickThroughTaskbar`) + Taskbar Dock Animation Plus | `windhawk/omega-mods.json` |
| **Animações estilo iOS**: no Explorer o conteúdo desliza ao navegar (voltar pela esquerda, avançar pela direita, itens surgem escalonados, abas de Propriedades animadas); menus de contexto abrem com fade + slide na curva da Apple; widgets usam a curva de folha do iOS e uma mola com um único quique. Tudo pausa no modo desempenho (o agente desliga as opções de animação de conteúdo e de menus do Windows, que esses mods respeitam) | Windhawk · File Explorer WinUI-Like Content Animation + Nilesoft Shell Animator (patch local 1.0-omega1: respeita a animação de menus) | `windhawk/omega-mods.json`, `zebar/omega/tokens.css` |
| **Subida da barra** com curva ease-out forte (não linear), na velocidade original e sincronizada com o monitor | Windhawk · Taskbar auto-hide speed | `windhawk/omega-mods.json` |
| **Configurações** em preto (tema OLED com a cor de destaque) | Windhawk · Windows 11 Settings Styler | `windhawk/omega-mods.json` |
| **Janela maximizada na tela** (painéis e pop-ups pequenos por cima não contam): a barra se esconde (o app usa a tela inteira; encostar na borda de baixo traz o dock) | Windhawk · Taskbar auto-hide when maximized; o agente avisa o dock (`chrome`) | `windhawk/omega-mods.json`, `battery/` |
| **Explorer**: abas em pílula, barra de navegação flutuante, busca/endereço em placas, fundo escuro neutro, rolagem suave com mola | Windhawk · File Explorer Styler (tema Omega, base no "Float") + Smooth Scroll for Win32 (com um patch local de 1 linha: a árvore de pastas fica com rolagem nativa, porque o mod a pintava de branco no tema escuro) | `windhawk/omega-mods.json` |
| **Janelas**: cantos de 16 px (padrão 8) e sem o contorno claro em volta | Windhawk · Custom Window Corner Radius + Window Border Customizer (injetam no `dwm.exe`; o instalador liga essa inclusão no Windhawk e o desinstalador desliga) | `windhawk/omega-mods.json` |
| Iniciar e Central de Notificações | Windhawk · Start Menu / Notification Center Styler, tema TintedGlass | `windhawk/omega-mods.json` |
| Menus de contexto | Nilesoft Shell + tema Omega | `shell/theme.nss` |
| **Bloco de Notas**: fonte cursiva vitoriana Pinyon Script (OFL), instalada só para o usuário e gravada nas configurações do próprio Bloco de Notas (com ele fechado) | `scripts/style-notepad.ps1` | `fonts/` |
| Sistema | modo escuro, transparência, **destaque menta** (paleta completa) | `scripts/apply-system.ps1` |

### Visual e movimento (desde 30/11/2026)
- **Paleta Apple, cor só com significado** (`tokens.css`): branco por padrão; azul `#0A84FF` seleção/progresso; verde `#30D158`
  só carregando/de volta online; laranja `#FF9F0A` timer/avisos; vermelho `#FF453A` crítico. O mesmo azul é a cor de destaque
  do Windows (`scripts/apply-system.ps1`), do menu de contexto (`shell/theme.nss`) e do foco no Explorer; o dock usa pontinhos
  brancos como o do Mac. Sem aura em shader, sem brilhos: o dock é preto puro.
- **Física de mola** (`zebar/omega/spring.js`): a curva do dock, a ampliação dos ícones e os painéis seguem uma mola
  amortecida resolvida em forma fechada (resposta/amortecimento, como no iOS). Mudar de estado no meio preserva posição e
  velocidade (sem o tranco das transições CSS) e o resultado independe da taxa de quadros; vigia de 1,5 s evita congelar no meio.
- **Motor de intenção** (`habits.txt` em `%USERPROFILE%\.omega`): aprende a saída de áudio que você escolhe para cada app
  (3 vezes, ≥ 80% de certeza) e troca sozinho quando o app vem para a frente.
- **Acesso pela borda**: a borda de baixo no centro traz o dock sobre app maximizado. Com jogo ou tela cheia na frente,
  nenhuma borda revela nada (Alt+Tab devolve o dock).
- **Esconder inteligente**: uma janela comum que encosta na faixa do dock o esconde (como no macOS); a borda de baixo o traz.
- **Pendências** (`dock/src/pendencias.rs`, `pend_ui.rs`, 12/12/2026): um ponto no canto do ícone, azul enquanto um navegador baixa algo (arquivos `.crdownload`/`.part` na pasta Downloads) e âmbar quando o app tem notificações na Central de Ações (do `wpndatabase.db`, o mesmo dos contadores) ou pediu atenção. Ao passar o mouse, o próprio dock se estica para cima (como no Iniciar, mas baixo) com os itens lado a lado sobre o ícone: o download com tamanho e velocidade (clique: mostra na pasta), a notificação com título e texto (clique: abre o app). As prévias das janelas ficam acima dela. Desliga em Ajustes → Dock → "Pendências dos apps".
- **Cliques**: Shift+clique = nova janela, Ctrl+Shift+clique = como administrador, roda do mouse sobre um ícone alterna entre
  as janelas do app, clique na capa da música abre o painel de mídia (`dock/src/media_ui.rs`, 22/12/2026):
  tempo para arrastar, anterior, tocar, próxima e, com mais de um app tocando, qual deles o dock segue; clique no título traz o app.
- **Lixeira** no dock: clique abre, botão direito esvazia (o Windows confirma), arquivos soltos nela vão para a Lixeira.
- **Iniciar que responde** (22/12, `answers.rs`): a busca do painel também faz contas (`1.500 x 3 + 10%`, `10% de 250`; Enter copia),
  acha arquivos e pastas pelo nome e roda comandos (`> ipconfig`: a resposta sai no painel, Esc para). Programa com janela abre
  normal. Os nomes ficam em `~/.omega/files.txt`, porque o índice do Windows só cobre `C:\Users`: discos fixos, sem pastas ocultas, de
  sistema, de programas, de jogos e de cache, até 500 mil arquivos. A lista é refeita com prioridade mínima quando você pesquisa e ela
  tem mais de 10 min; Downloads, Área de Trabalho e Documentos são olhados na hora. Não busca dentro dos arquivos.
- **Notas na tela**, refeitas (22/12; `dock/src/notes.rs` a janela, `note_text.rs` as regras do texto, com testes). Vidro na cor da nota,
  primeira linha como título, contorno aceso ao escrever. Botões do topo só sob o mouse ou escrevendo: paleta de 7 cores, estilos quando
  há texto selecionado, "mais" (atrás/na frente das janelas, duplicar, copiar, tirar os feitos, recolher). O rodapé diz o que o botão faz
  ou quanto da lista está feito. `[] ` vira tarefa, `- ` marcador, `1. ` numera; Tab recua; Alt+↑/↓ move a linha; Ctrl+B/I/U/M;
  Ctrl+Z/Y; Ctrl+roda muda o tamanho; endereços abrem com um clique. Movida, encosta nas bordas da tela e nas outras (não com Shift);
  redimensiona por qualquer borda; dois cliques no topo recolhem. Apagar deixa "Desfazer" por 6 s e guarda a nota 30 dias
  (`trash` no `~/.omega/notes.json`, até 30). Botão direito no ícone: lista, arrumar, recuperar; botão do meio: nota nova. A busca do
  Iniciar também acha notas. Probe: 13 = o botão, 99 = o menu; o estado lista cada nota com seus botões.
  Desde 23/12: lembretes (`@15:30`, `@25/12 9h`; `when.rs`), contas (`12*3=`, `total=` soma as linhas acima), Win+Alt+N de
  qualquer lugar, brilho ao concluir a lista e gravação em duas etapas, com cópia diária em `notes.bak.json`.
- **Painel do relógio** (23/12; `clock_ui.rs`): hora, calendário com um ponto nos dias que têm lembrete nas notas, novo lembrete
  no dia clicado e timer, que conta no próprio relógio e sobrevive a um reinício (`~/.omega/timer.txt`). Botão direito:
  notificações do Windows. Números que rolam: `digits.rs`. Probe: 200 = o painel, 201 = mês seguinte, 240 + N = o dia N.
- **Sem internet** (23/12; `net.rs`): ícone âmbar quando há rede mas o Windows não alcança a internet
  (`GetNetworkConnectivityHint`; antes bastava haver roteador). Probe 202 simula até a próxima leitura (15 s).
- **Consumo** (23/12): lista de apps, downloads, bandeja, mídia e Claude reagem a eventos do Windows em vez de consultar em laço.
- **Prateleira** no dock (22/12): arquivos e pastas soltos nela esperam ali, mesmo depois de reiniciar. Clique abre o painel:
  arrastar o topo leva todos, arrastar um leva só ele; compactar em .zip, converter imagens em JPG ou PNG, reduzir para 1920 px,
  copiar, enviar (janela de compartilhar do Windows) e limpar. Guarda só os caminhos (`~/.omega/shelf.json`): o original nunca é
  movido nem alterado, e arquivo novo nunca toma o nome de um que existe. `shelf.rs` (arquivos) e `shelf_ui.rs` (painel); o zip usa
  a biblioteca `zip`, porque o `tar.exe` do Windows trava com certos nomes. Imagem CMYK é recusada. Juntar PDF não existe.
- **Soltar arquivos num app** (`drop_open` em `dock/src/agent_win.rs`, 22/12/2026): todos abrem juntos naquele app. App comum recebe
  a lista na linha de comando (dividida se passar do limite do Windows, ~32 mil caracteres); app da Loja, pelo "Abrir com" do
  Windows. O que o app da Loja não aceita, e o que cai no Explorador, abre no app padrão de cada arquivo, até 15 por vez.
- **Avisos** como notificações do Windows (AUMID `OmegaWin.Dock`): bateria baixa de fone/mouse e os avisos `warn`/`error` da
  RAM e da GPU; o mesmo aviso no máximo a cada 10 min.
- **Por eventos**: o agente não varre mais as janelas em intervalo fixo; ganchos de WinEvent (fora de processo) o acordam
  quando uma janela listada muda ou uma nova aparece.
- **Squircle** real (`corner-shape: squircle`, WebView2 ≥ 139) nos cartões e na capa.

### Dock nativo (`dock/`, Rust)
**Ativo desde 04/12/2026** (tarefa de logon "Omega-Win Dock"; a tarefa "Omega-Win Zebar" fica desativada, não apagada).
Substituto do dock do Zebar sem WebView2: **~7–14 MB e 0% de CPU parado** (o Zebar com WebView2 usa ~305 MB e ~2% de um núcleo).
Windows.UI.Composition com **desfoque real** atrás da pílula (HostBackdropBrush), o mesmo contorno vivo do `tray.js` (a borda
de cima incha sob o cursor numa gaussiana que some nas pontas; ícones crescem e os vizinhos abrem espaço) e as molas do
`spring.js` portadas para Rust (preservam a velocidade; passo por quadro do monitor só enquanto algo se move). **O agente roda
dentro do dock desde 07/12/2026** (`dock/src/agent.rs`, `agent_win.rs`, `agent_sys.rs`, portados do C# com os mesmos comandos;
o `omega-battery.exe` não é mais iniciado): apps fixados e abertos com ícones, indicadores, clique (Shift = nova janela,
Ctrl+Shift = admin, cliques repetidos alternam janelas), menu do botão direito (no vidro do próprio dock: `menu_ui.rs`), esconder sobre janela maximizada/tela cheia/jogo
e revelar pela borda. Também traz tudo o que o `tray.html` tinha: Iniciar, prévias das janelas com X para fechar, jump lists,
arrastar para reordenar, soltar arquivos, Lixeira, mídia tocando, ícones da bandeja dos apps de fundo (o `systray-util` do Zebar,
em `dock/src/systray/`), rede, som (painel com as saídas), brilho, unidades, Ferramenta de Captura, relógio (notificações), anéis
de bateria dos periféricos e mostrar a área de trabalho. **Badges** (07/12/2026, `dock/src/badges.rs`): contador vermelho no
canto do ícone (ou um ponto, para "mensagem nova") vindo das notificações de badge do Windows, que apps da Store usam (WhatsApp,
Teams, Outlook, Xbox). O dock lê o banco de notificações do usuário só para leitura, pelo SQLite do próprio Windows, ao mudar.
**Progresso e ícones sobrepostos** (22/12/2026, `dock/src/taskband.rs`, `ring.rs`): o que os apps mandam ao botão deles na barra
(`ITaskbarList3`) vira um anel em volta do ícone (azul, âmbar em pausa, vermelho com erro, girando sem porcentagem) e o ícone
sobreposto deles (Discord, Telegram desktop) no lugar do contador. O Windows entrega isso à janela da propriedade `TaskbandHWND`
da primeira `Shell_TrayWnd`, que com o dock aberto é a dele; tudo é repassado ao Explorer, e com o dock fechado volta sozinho para
ele. Mensagens não documentadas (conferidas no build 26300). O motor de RAM nunca comprime o `omega-dock` (lista `NeverTrim`).
`dock\build.ps1` compila e testa; `dock\install.ps1` troca o Zebar pelo dock nativo (sem UAC); `dock\install.ps1 -Uninstall` volta.

**Animações (07/12/2026)**: pixel art quadro a quadro, a 12 quadros por segundo e só enquanto aparecem (`dock/src/pixel.rs`,
`clawd.rs`, `omega.rs`). Cada pixel da arte é uma célula do compositor, e um quadro só troca a cor das células que mudaram, sem
desenhar nada: ~1,2% de um núcleo com o mascote animando e 0 sem ele. Pintar uma superfície pelo Direct2D em software custava bem mais.
O brilho do texto de status roda no compositor (`anim.rs`). Para ver os quadros sem tela: `cargo test --release sheet -- --ignored`
grava folhas de contato em `%TEMP%\omega-frames`.
- **Anéis de bateria**: só o círculo, mais grosso (traço 4), sem número; azul `#3884fc` acima de 50%, laranja de 21 a 50%, vermelho
  até 20%. O raio dentro indica carregando; a porcentagem fica no rótulo ao passar o mouse.
- **Claude trabalhando** (depois das baterias): o mascote do Claude Code (o bichinho em blocos do terminal, com pixels duas vezes mais
  altos que largos como no banner do CLI) encena o que o Claude está fazendo:
  - **Lendo**: óculos de leitura e uma folha. Na entrada, os óculos descem, a mão vai ao bolso e tira a folha, que desdobra no
    caminho. No laço, os olhos varrem as linhas e a página vira. Na saída, ele dobra a folha, guarda no bolso, tira os óculos.
  - **Editando**: puxa o notebook e digita, com linhas de código aparecendo e o cursor correndo.
  - **Executando**: terminal com `>` e barra de progresso.
  - **Pesquisando**: um globo girando na tela.
  - **Procurando**: lupa varrendo a cena, e um "!".
  - **Pensando**: olha para cima; os pontinhos sobem e o balão aparece com ✻; na saída o balão estoura.
  - **Planejando**: prancheta com itens sendo marcados.
  - **Delegando**: ajudantes em miniatura saem trotando.
  - **Aguardando você**: "?" em âmbar sobre a cabeça e um aceno; o ícone quica uma vez.
  - **Pronto** (o Claude terminou a vez dele): a prancheta com tudo marcado, rótulo branco fixo e o ícone quica uma vez; some
    sozinho em 3 min ou quando você manda a próxima mensagem.
  Trocar de atividade toca a saída da atual e a entrada da nova. Entre editar, executar e pesquisar só a tela do notebook troca. Um
  "Pensando" curto entre duas ferramentas não é encenado: precisa durar 2 s. Ao lado fica o status com o brilho do "Thinking…" do
  CLI, e embaixo o arquivo ou a descrição do comando. O status vem dos hooks do Claude Code em `~/.claude/settings.json`
  (UserPromptSubmit, PreToolUse, PostToolUse, PostToolUseFailure, Notification, PermissionRequest, Stop, StopFailure, Interrupt,
  SessionStart, SessionEnd, PreCompact, PostCompact, SubagentStart → `omega-dock.exe --claude-hook`), que gravam uma linha por
  sessão em `%USERPROFILE%\.omega\claude\`, com o processo do Claude Code dono dela. Além do trabalho, ele encena o resto: Olá
  (sessão nova), Pronto (pulo + ✓), Descansando (cochila após 1 min parado), Até logo (acena e sai andando ao fechar o Claude,
  mesmo se o processo morrer), Sem créditos (carteira vazia, sai uma traça), Limite atingido (ampulheta), Sem login (cadeado),
  Sobrecarregado (vapor), Erro (raio, olhos de X), Ops (ferramenta falhou), Compactando (amassa papéis num cubo) e Interrompido
  (placa de pare). O dock vigia a pasta por notificação de mudança e os processos do Claude, sem polling. Uma sessão sem
  atualização há 30 min expira. Clicar traz a janela do Claude.
- **Pílula "Modo Omega"** (canto superior direito, quando um jogo vem para a frente; não para vídeo em tela cheia, nem de novo num
  Alt+Tab dentro de 2 min), em pixel art, ~5 s:
  - O Omeguinha (um Ω azul com olhos, cujos pés são os pés do Ω) cai e aterrissa amassando, e um headset gamer desce na cabeça dele.
  - "MODO OMEGA" pula letra a letra, depois as letras caem.
  - Entra um pente de RAM, o Ω pula em cima e pisa duas vezes: os chips se apertam (o Modo Console comprimindo os apps de fundo),
    voam "+" de memória liberada e aparece um ✓.
  - Ele pisca e a pílula fecha.
  É uma janela própria, que não recebe foco nem cliques. `omega-dock.exe --demo` toca a animação sem jogo.

### Marca (07/12/2026)
O logo é o **Ω de pixel**: o Ω montado numa grade de 8 × 8 blocos, no idioma da pixel art das animações, com o nome OMEGA em
letras de pixel desenhadas para ele. O guia de uso está em `brand/logo/GUIA.md`; os mestres, as variantes, os ícones e a
apresentação estão em `brand/logo/final/` (refeitos por `kit.py`). Já está aplicado em:
- o ícone das abas do painel ao vivo;
- o ícone das notificações (`%USERPROFILE%\.omega\omega-toast.png`);
- o Omeguinha do instalador (`setup/`);
- o Omeguinha da pílula do Modo Omega, que é o mesmo Ω com olhos.

O azul de destaque do dock (`gfx::BLUE`) é o azul da marca. O botão Iniciar continua com o logo do Windows, pintado nesse
azul (08/12/2026): o Ω não vai na barra de tarefas.

Mouse e revelar (07/12/2026):
- O dock só volta quando o cursor encosta na última linha de pixels da tela. Enquanto ele desliza para se esconder, o mouse
  passando perto não o chama de volta.
- Arrastar (08/12/2026): qualquer item da barra (Iniciar, apps, relógio, baterias, separadores, o Claude…) pode trocar de
  lugar. Mova o cursor com o botão apertado, ou só segure por um instante: o item sobe e cresce, segue o mouse, e os outros
  deslizam em mola para abrir espaço. Ao soltar, tudo pousa no lugar novo. A ordem fica em `%USERPROFILE%\.omega\dock-order.txt`.
  Itens novos entram logo depois do item que vinha antes deles no padrão, e separadores sobrando nas pontas ou em dupla somem
  sozinhos. Mover apps fixados também muda a ordem dos fixados do Windows. Para voltar ao padrão: clique direito no Iniciar →
  "Restaurar a ordem da barra". O padrão (o que uma instalação nova mostra) é o arranjo de 08/12/2026: Iniciar, apps |
  (mídia |) Claude, baterias, ícones ocultos, rede, som, brilho, unidades, captura, relógio, Prateleira, Lixeira, área de trabalho.
- O mouse só conta dentro da pílula e dos ícones ampliados logo acima dela. A parte transparente da janela não reage nem
  segura cliques.

### Ajustes (no dock desde 11/12/2026; antes, um painel web de 07/12/2026)
Dentro do painel do Iniciar do dock (`dock/src/ajustes.rs`): engrenagem no rodapé, botão direito no Iniciar → "Personalizar o
Omega…", ou `omega-dock --ajustes` (WM_APP + 9, usado pelo último botão do instalador). Telas no estilo dos Ajustes do iPhone, com
os mesmos textos e opções da antiga página `ram/settings.html` (removida; `/settings` agora só diz onde os ajustes foram). O dock
lê e grava pela mesma API do motor de RAM (`ram/core/src/prefs.rs`): só loopback, token por execução (agora em `/api/token`), e o
servidor confere tipo, limite e formato de cada valor antes de gravar. Tudo salva sozinho e vale na hora, sem reiniciar.
Numa instalação "só o deck" (17/12/2026), sem motor de RAM, o dock grava direto em `~/.omega/settings.json` e os Ajustes
mostram só Dock e Baterias, com uma nota de como ter o resto.
Ações sem volta (esvaziar a Lixeira, reiniciar, desligar, sair, restaurar padrões, desinstalar) pedem para segurar um botão numa
cápsula que sai do dock (`dock/src/alerta.rs`), no lugar das caixas do Windows.
- **Dock**:
  - Cada item da pílula liga e desliga: Prateleira, Lixeira, música, ícones ocultos, rede, som, brilho, unidades, Captura, relógio, baterias,
    Claude e área de trabalho.
  - Comportamento: ampliação dos ícones, esconder sobre janelas maximizadas, largura da borda que revela, prévias e o tempo até
    elas, contadores de notificação, Win+1..9.
  - A pílula do Modo Omega, com um botão para tocá-la.
- **Baterias**: quantos anéis aparecem, o nível de bateria baixa (anel vermelho e notificação) e um nome para cada dispositivo.
- **Memória**:
  - **Apps protegidos**, que nunca são comprimidos, congelados, limitados nem contidos. Escolhe-se entre os apps abertos ou pelo
    nome; os que o Omega já protege aparecem bloqueados.
  - As políticas P1 a P7 (a P8 fica em Jogos e desempenho), e os ajustes de tempo ocioso (P1, P6) e do teto da P7.
- **Modo Console**:
  - Ligar e desligar, e o tempo de espera antes de congelar.
  - A lista do que pode ser congelado: tirar itens do padrão e adicionar outros.
  - Um botão para descongelar tudo.
- **Jogos**:
  - Pastas e programas que são jogos, e programas que não são (valem no dock, no motor de RAM e na GPU).
  - Modo desempenho, com animações e transparência separadas.
  - As regras da GPU (GameBarPresenceWriter, sincronização VRR).
- **Áudio**: ligar e desligar a troca automática de saída, e ver e apagar o que ela aprendeu.
- **Notificações**: avisos do motor e da GPU; bateria baixa.
- **Restaurar padrões**.

Onde cada escolha fica:
- As escolhas novas ficam em `%USERPROFILE%\.omega\settings.json`, lido por `settings.rs` (o mesmo arquivo em `ram/core`,
  `gpu/core` e `dock`), que relê quando o arquivo muda.
- O que já tinha arquivo próprio continua nele: `ram\policies.txt`, `gpu\rules.txt` e `habits.txt`.
- O dock grava `dock-devices.json` (baterias e saídas de som com nome) para o painel listar.

### Baterias
Lidas pelo agente do dock (`dock/src/agent_sys.rs`; antes `omega-battery.exe`, C#, que o Zebar ainda usa se for religado):
- **Bluetooth** (clássico e BLE): propriedade `{104EA319-…} 2` que o Windows preenche — fones, headsets, mouses/teclados BT.
- **Receptores 2.4G Compx (VID 25A7)**: feature report `0x08`/cmd `0x04`, resposta no report `0x09` (byte 6 = %, byte 7 = carregando).
  Protocolo de [redragon-mouse-linux](https://github.com/rajchauhan28/redragon-mouse-linux) (MIT). Mouse dormindo → última leitura, esmaecida.
- Lê a cada 30 s e 2 s depois de um dispositivo conectar/desconectar; nunca com tela cheia ou jogo na frente.

Logitech HID++, Razer e Corsair não estão implementados (ponto de extensão: `batteries()` em `dock/src/agent_sys.rs`).
Nomes amigáveis: `ALIASES` em `zebar/omega/shared.js`.

### Mods do Windhawk sem abrir o app
`scripts/install-windhawk-mods.ps1` faz o mesmo que o app do Windhawk: compila `windhawk/mods/<id>.wh.cpp` (fontes oficiais de
[windhawk-mods](https://github.com/ramensoftware/windhawk-mods)) com o clang embutido e grava `HKLM\SOFTWARE\Windhawk\Engine\Mods\<id>`.
Os mods aparecem normalmente no app do Windhawk. Recompila só quando a versão muda; as configurações são sempre regravadas.
Cada execução pede **um UAC** (configuração em HKLM — proposital, já que mods injetam código em processos do sistema).

### Desempenho medido
| Componente | CPU em repouso | Memória |
|---|---|---|
| Zebar (dock, WebView2) + agente | ~0–1% de 1 núcleo em repouso | ~200 MB de memória privada (um WebView2 só: o agente fecha a janela de configurações oculta do Zebar, que mantinha um segundo WebView2 de ~130 MB) |
| Agente (baterias, capa do álbum, tela cheia, foco da barra) | ~0,8–1,4% de 1 núcleo, varia com a atividade da área de trabalho (A/B em 04/12/2026, 3 rodadas com duas cópias lado a lado: tirar a sondagem do cursor e a capa do álbum economizou só 0–0,2%; o custo é a varredura de janelas a cada 1 s e a relistagem de apps a cada evento de janela). Medido por peça (5 cópias lado a lado,
desligando uma de cada vez): varredura de janelas −0,08%, hábitos de áudio −0,06%, **relistagem completa de apps a cada ~2 s −0,29%**
(a maior). Por isso a lista de apps passou a ser só por evento de janela, com uma varredura de segurança a cada 30 s: agente instalado
0,78% → **0,55–0,60%** (2 rodadas lado a lado), abrir e fechar uma janela ainda atualiza a lista em 0,2 s. Desde 04/12 a borda inferior (`dock/src/edge.rs`, gancho de mouse só sem jogo/tela cheia) e a capa do álbum (`dock/src/media.rs`, uma vez por faixa) vêm do dock em Rust; o agente recebe `nohot`/`noart` | ~37 MB |
| Dock nativo com o agente dentro (07/12/2026) | threads do agente perto de 0%; a CPU que aparece é a interface animando enquanto é usada | **26 MB** privados no total (antes: dock 21 MB + agente C# 43 MB = 64 MB; agente medido a 0,70% de um núcleo antes da troca) |
| Mods Windhawk / Nilesoft | dentro do explorer.exe | desprezível |

### Camada GPU (`omega-gpu`)
Programa próprio, **em Rust desde 07/12/2026** (`gpu/core`, ~22 MB privados contra ~38 MB do C# em `gpu/agent/OmegaGpu.cs`; mesma linha de comando, arquivos e regras, e os backups do driver saem idênticos byte a byte; `gpu\core\build.ps1` compila e testa, `gpu\install-gpu-layer.ps1 -CSharp` volta ao C#). Tarefa de logon **"Omega-Win GPU"**, usuário comum, acorda a cada 2 s, que trabalha **ao lado** do driver NVIDIA, só por interfaces oficiais: **NVML** (telemetria) e **NVAPI DRS** (banco de perfis do driver; ids do repositório aberto github.com/NVIDIA/nvapi). Não toca em arquivos do driver nem escreve clocks/tensão.
- **Vigia de driver**: a cada minuto compara a versão; numa atualização registra, avisa que o cache de shaders foi zerado, **revalida** NVML/DRS e cada configuração gerenciada (`state.txt` → `drsUsable`; regras de DRS ficam suspensas se algo não validar) e faz backup.
- **Regra `gamebar-presence`** (ligada): com um jogo em foco, encerra o `GameBarPresenceWriter`. Medido no The Last of Us Part I (5 jogadas): FPS médio **+8%**, 0,1% low **+16%**, travadas **−35%**. `omega-gpu.exe --rule gamebar-presence off` desliga.
- **Regra `vrr-sync`** (ligada, espera confirmação): durante um jogo consulta `NvAPI_Disp_GetVRRInfo`; só quando o driver diz que o **VRR é possível** aplica no perfil global **VSync forçado + limite de FPS = Hz − 3** (237 no monitor de 240 Hz), o arranjo sem rasgo e sem fila de VSync. Valores anteriores em `vrr-ledger.txt`; reverte sozinha se o VRR sumir por 2 sessões ou se o guardião detectar falha. Diagnóstico: as capturas sem VRR mostravam 100% dos quadros presos à grade de 4,17 ms (trepidação 8,3/12,5 ms). Manual: `--vrr`, `--vrr-apply`, `--vrr-revert`.
- **Avisos**: a camada grava em `events.jsonl` (driver atualizado, VRAM no limite, G-SYNC ativado, ajustes desfeitos).
- **Telemetria por sessão** (`sessions\*.json`): clock, energia, temperatura, uso, pico de VRAM, PCIe; alerta VRAM ≥ 95% (placa de 8 GB), limite de energia/térmico, PCIe abaixo de Gen4.
- **Guardião**: vigia resets do driver (4101/nvlddmkm) e crashes de jogos; mudanças de DRS feitas pela camada ficam num diário com o backup anterior e são revertidas automaticamente se algo quebrar.
- Dados em `%USERPROFILE%\.omega\gpu` (backups: o `-original`, de antes de tudo, nunca é apagado). CLI: `--status`, `--backup`, `--restore [arquivo]` (admin), `--selftest`.
- Instalar/remover: `gpu\install-gpu-layer.ps1` (prova backup→restore antes de ativar) / `gpu\uninstall-gpu-layer.ps1 [-RestoreDriverSettings] [-Purge]` (1 UAC).

**P1 ativa desde a v0.2 (pré-compressão).** Experimento controlado (`ram\lab\run-p1-ab.ps1`: app ocioso sintético de 3 GB + "jogo" carregando 4 GB, 2 rodadas A/B): reativo do Windows = maior travada **1.440/300 ms** e **12** travadas > 50 ms; com o app ocioso pré-comprimido = **31/4,8 ms** e **0** travadas; carga 35–68% mais rápida. Custo medido: o app ocioso leva 2–3 s para "acordar". Por isso a P1 só age quando um **jogo/app pesado entra em foco** ou há falta de memória prevista, só em apps **ociosos há 15+ min** (navegador, apps comuns), nunca em Discord/Spotify, ferramentas de dev, widgets do Omega, sistema ou anti-cheat, no máximo 1×/30 min por app (`EmptyWorkingSet`: as páginas vão para o depósito comprimido nativo). Cada ação vai para `decisions.log` e para o painel. Desligar: `omega-ram.exe --policy p1 off`.

**P2 ativa desde a v0.3 (prioridade de memória).** Com jogo/app pesado em foco, os apps de fundo vão para `MEMORY_PRIORITY_LOW` (inclusive processos novos que surgirem) e voltam ao normal quando ele sai de foco. As páginas em cache carregam a prioridade de quem as leu, e o Windows descarta as de prioridade baixa primeiro. Experimento (`ram\lab\run-p2-ab.ps1`, fundo lendo 9 GB, 2 rodadas): o "jogo" relendo seus 1,5 GB levou **3,15 s com 384 mil páginas do disco** (fundo em prioridade normal) contra **0,19 s e 0–13 páginas** (fundo em prioridade baixa). Sem o custo da P1: nada é comprimido. Desligar: `omega-ram.exe --policy p2 off`.

### Omega RAM Engine (`ram/`) — v1.0, P1 + P2 + P3 + perito + cérebro · [validação final](../ram/VALIDACAO.md)
**Motor em Rust desde 04/12/2026** (`ram/core/`, porte 1:1 do C# em `ram/engine/`, que continua compilável): mesmos arquivos,
diários, `brain.json`, painel e linha de comando, então os dois motores se entendem e trocar é um comando
(`ram\install-ram-engine.ps1` = Rust, `-CSharp` = volta ao C#). Medido no lugar do C#: **13,5 MB privados contra 37,3 MB**,
0,18% de um núcleo. Mesmas leituras lado a lado (grupos, classificação, memória, depósito comprimido). Sem WMI (pagefile lido do
kernel, VRAM pelo PDH) e sem .NET; o `pdh.dll` é carregado em tempo de execução (o toolchain GNU não traz a biblioteca de
importação). `ram\core\build.ps1` compila e roda o autoteste: as 66 verificações do C# mais as do porte (offsets das estruturas
do kernel conferidos contra este processo, compatibilidade dos diários e do `brain.json` gravado pelo C#). Correções de 04/12
nos dois motores: `--selftest`/`--once` só observam (antes podiam comprimir, congelar ou pausar serviços), números reais do
depósito comprimido (`SystemStoreInformation`: lógico, físico, quanto foi para o pagefile) e uma linha "efeito real" 30 s depois
de cada ação de P1/P5/P6, e o sinal da P6 passou a ser o crescimento da memória privada (as faltas de página incluíam memória nova).

`omega-ram.exe` (tarefa de logon **"Omega-Win RAM"**, usuário comum, ~14 MB, prioridade abaixo do normal): a cada 2 s lê memória física (livre, standby, modificada, em uso), **depósito comprimido** do Windows, commit/limite, faltas de página (hard/soft), pagefile e o app em foco via PDH (nomes de contador em inglês, independentes do idioma); a cada 10 s agrupa os processos **sem abrir nenhum** (anti-cheat e sistema nunca são alvo) e os classifica (jogo, app pesado, navegador, comunicação, dev, app, sistema), aprendendo quando cada app esteve em foco. Calcula um **índice de pressão 0–100** e a **previsão de memória disponível em 60 s** (regressão linear dos últimos 60 s). Políticas (cada uma provada antes em `ram\lab`; ligar/desligar nos **interruptores do painel** ou com `omega-ram.exe --policy p1|p2|p3 on|off | Out-Host` (omega-ram e omega-gpu não têm janela de console, então a saída só aparece por pipe; antes, fechar a janela que a tarefa abria matava o agente); ações em `decisions.log`; nunca fecham apps). O painel só aceita alterações com o token gerado a cada início do engine (entregue apenas dentro da página) e com Host local, então nenhum site aberto no navegador consegue mexer nelas:
- **P1 pré-compressão**: `EmptyWorkingSet` em apps de fundo ociosos ≥ 15 min (> 200 MB; nunca voz/música, widgets, dev, anti-cheat, Defender) quando um jogo/app pesado entra em foco, quando a previsão aponta falta, ou **preditivamente**: quando um app pesado que o engine já viu usar mais memória do que a livre (pico aprendido em `apps.txt`) *começa a abrir*. Lab: travadas > 50 ms 12 → 0. **Por aba** (v0.8): o Chromium mantém abas ociosas inteiras na RAM (medido: aba do Opera com 16 ms de CPU em 30 s ocupando 2,7 GB) e a P1 pulava o navegador em foco; agora cada processo do navegador é acompanhado (CPU a cada 60 s, PID + horário de início) e os ociosos há 10+ min (< 300 ms de CPU/min) entram nos mesmos gatilhos, sem fechar nem recarregar a aba. Teste real nessa aba: −2,58 GB de RAM, depósito comprimido +0,73 GB (~3,5:1), disponível 4,96 → 6,3–7,0 GB, mas ela **puxou tudo de volta em ~3 min** (o coletor de lixo do JavaScript percorre a memória inteira com a CPU ainda "ociosa"). Por isso o engine aprende: aba comprimida que recarrega > 50% em 10 min não é mais comprimida enquanto viver. Abas realmente ociosas ficam comprimidas (teste real: 209 MB → 2 MB → 5 MB após 4 min; 91 MB → 2 MB → 30 MB).
- **P2 prioridade de memória**: apps de fundo em prioridade de memória LOW enquanto jogo/app pesado está em foco; restaurada ao sair. Lab: releitura do "jogo" 3,15 s → 0,19 s.
- **P3 avisos**: commit ≥ 90% do limite → aviso em `events.jsonl` para salvar o trabalho (≥ 97% vermelho; no máx. 1 a cada 15 min). **Pagefile** (verificado de hora em hora, nunca alterado): medido como já correto (gerenciado pelo sistema, NVMe, 25 GB, pico 3,7 GB, limite de commit 41 GB); avisa só se for desligado, se o disco dele ficar com < 10 GB livres (não consegue crescer) ou se um tamanho fixo passar de 80% de uso. **App vazando memória**: a cada 5 min guarda a memória privada de cada app (3 h); avisa se cresceu ≥ 800 MB e ≥ 40% em ≥ 2 h de forma constante (ajuste linear R² ≥ 0,8, então um salto único ao abrir um arquivo não conta) com quase o mesmo número de processos (±2); jogos e apps pesados ficam de fora; no máx. 1 aviso por app a cada 6 h; nunca fecha nada. **VRAM transbordando**: com jogo em foco, > 600 MB de memória compartilhada da GPU no processo do jogo (a placa de 8 GB encheu e o driver passou a usar a RAM) → aviso na ilha (1 a cada 20 min).

Avisos vão para `events.jsonl` (`{"type":"ram",…}`), como os da GPU.

**Perito de travadas** (`ram/engine/Perito.cs`, desde 30/11/2026): com um jogo em foco, o PresentMon (sem admin, o usuário está em
*Performance Log Users*) transmite cada quadro e o engine amostra o sistema 10x/s (leituras de disco por falta de página, MB/s,
DPC/interrupção) e ~3x/s a CPU e as faltas de página **por processo** via `NtQuerySystemInformation` (nenhum processo é aberto:
jogo e anti-cheat intocados). Só contam quadros com o jogo na frente, a partir de 2 s depois de ele voltar (desde 22/12/2026; antes, até 1 min fora de foco entrava na conta, e o limite de ~30 FPS do Valorant em segundo plano virava travada). Travada = quadro > 2,5× a mediana e +20 ms; o veredito é o que disparou no mesmo instante
(disco, driver, outro processo) ou, sem culpado externo, o próprio quadro (CPU ocupada = shader/carregamento; GPU = cena pesada).
Intervalo regular entre travadas vira "periódica a cada X s". Ao fim da sessão: resumo em `events.jsonl`, `stutter-<jogo>-<hora>.txt` e
`stutters.log`. `omega-ram.exe --perito <frames.csv>` analisa capturas gravadas. Validação nas 5 capturas do The Last of Us:
achou sozinho a travada **periódica de 5,0 s** nas duas sessões com o `GameBarPresenceWriter` rodando e nenhuma periodicidade
nas três depois de removê-lo (mesma conclusão da regra `gamebar-presence`, tirada à mão). Custo medido: ~0,1% de CPU.

**P4 reidratação** (`ram/engine/Rehydrate.cs`): quando o jogo/app pesado que fez a P1 comprimir **fecha**, a P4 devolve à RAM,
em segundo plano, exatamente as páginas que cada app tinha antes de ser comprimido — voltar a eles fica instantâneo. Lab
(`ram\lab\run-rehydrate-ab.ps1`, app de 1,2 GB, 2 rodadas): reabrir levava **1,2 s** comprimido e **3–5 ms** reidratado;
`PrefetchVirtualMemory` é negado para outros processos (erro 5), então as páginas são lidas (`ReadProcessMemory`) num buffer
descartado e zerado — nada é guardado. Só o que estava residente: logo antes da P1, `QueryWorkingSet` registra as páginas privadas
em RAM (autoteste: de 512 MB reservados e 128 MB usados, reidrata 128 MB — sem inflar). Só apps que a P1 comprimiu, mesmo PID +
horário de início, dentro da memória livre menos 2 GB, do mais recente para o mais antigo.

**P5 Modo Console** (`ram/engine/Console.cs`, desde 03/12/2026): com um jogo em foco há 10 s, **congela** (`NtSuspendProcess`) e comprime
os apps de fundo aprovados — navegadores, Claude, Adobe em segundo plano, OneDrive/Google Drive e o launcher da Epic (este só quando o
jogo não é da Epic) — e pede à tarefa SYSTEM **"Omega-Win Console ON"** que pare serviços vistos nos logs de travadas (indexador,
telemetria, spooler, atualizadores da Adobe; Windows Update só se nenhuma atualização estiver instalando). Por que congelar: comprimir um
Opera em uso devolveu 1,1 GB dos 3,35 GB à RAM em 60 s (medido); congelado, ele não consegue puxar as páginas de volta. Alt-tab
descongela na hora (janela congelada pareceria travada) e recongela 10 s depois de voltar ao jogo; fechar o jogo descongela, religa os
serviços e a P4 reidrata. Nunca: voz/música, anti-cheat, Explorer, widgets do Omega, apps da Store que o Windows já suspende.
**Saída segura, 3 camadas independentes:** (1) nada permanente muda — serviços são parados, nunca reconfigurados; **reiniciar resolve
100%**; (2) **"Sair do Modo Console"** no Iniciar (**Ctrl+Alt+Shift+End**, tratado pelo Explorer, não pelo motor) e na Área de Trabalho
roda `omega-ram.exe --thaw`: retoma o diário `frozen.txt` e qualquer app aprovado totalmente suspenso, religa os serviços e segura a P5
até o jogo fechar; (3) o diário (PID + horário de início) é retomado no próximo início do motor após uma queda. Testado: tarefas
ON/OFF rodam sem UAC; atalho descongelou um processo de teste. Ganho em jogo ainda não medido. Instalar/remover:
`ram\install-console.ps1 [-Uninstall]` (1 UAC); desligar: `omega-ram.exe --policy p5 off`.

**P6 compressão contínua** (`ram/engine/Senpai.cs`, experimento desde 03/12/2026, inspirado no TMO/Senpai da Meta, ASPLOS 2022, e na
"far memory" do Google, ASPLOS 2019): em vez de comprimir só quando um jogo chega, comprime aos poucos, o dia todo, a memória fria de
processos ociosos (< 1% de um núcleo, app sem foco há 10+ min, ≥ 64 MB privados) e aprende por app quanto volta: cada processo
comprimido é medido de novo depois de 5 min; o rebote (média móvel) alonga o intervalo até a próxima vez (10 min → 50 min a 50%) e quem
puxa de volta > 70% fica de fora por 2 h. Só age com menos de 35% da RAM disponível, nunca com jogo/app pesado em foco (P1/P5), CPU
> 60% ou paginação do disco; no máximo 1,5 GB por minuto, pela metade enquanto o que foi comprimido volta > 50 MB/min. Lê os processos
num retrato do sistema por PID (sem abrir nenhum; offsets verificados pelo autoteste). A cada 10 min o log registra disponível médio,
GB mantidos fora da RAM e MB/min de volta — os números do A/B (`--policy p6 off|on`).

**P8 o disco do jogo primeiro** (`ram/core/src/p8.rs`, 22/12/2026, ligada por padrão): com um jogo na frente, os apps de fundo leem e
gravam em prioridade de disco baixa (`ProcessIoPriority`), e o Windows atende o jogo antes. Medido neste PC, leitura de 64 KB com outro
programa lendo sem parar (mediana): SSD SATA 9,2 → 0,4 ms (sozinho 0,3), NVMe 1,7 → 0,3 ms. Ficam de fora o jogo, os protegidos,
anti-cheat, gravadores (OBS…), GameInput/Xbox, o que mora em `\windows\` e o próprio Omega; serviços e programas elevados não podem ser
abertos sem admin. Volta ao normal pelo gancho de foco da P5 na hora do Alt+Tab. Diário `io.txt`, desfeito no próximo início do motor
e por `--thaw`. Falta medir numa partida real (compare no `ab-report.ps1`: `P3` × `P3 P8`).

**P7 teto de memória** (`ram/core/src/p7.rs`, experimento de 04/12/2026, **desligada por padrão**: `omega-ram.exe --policy p7 on`):
com ela ligada, a P6 põe um teto rígido no conjunto de trabalho do app ocioso (30% da memória privada, mínimo 64 MB) em vez de
esvaziá-lo; o próprio envelhecimento do kernel escolhe o que sai (o mais antigo primeiro), então o que o app usa de verdade fica.
Laboratório (`ram\lab\CompressLab.cs cap`, app de 1 GB com 150 MB quentes): **2.795 faltas quentes contra 29.768** do
`EmptyWorkingSet`, mantendo 84% da economia. O teto persiste se o motor cair, por isso vai para o diário `capped.txt` (PID +
início) e é solto: **na hora em que o app volta ao primeiro plano** (o mesmo gancho de foco da P5), quando ele volta a trabalhar
(> 1% de um núcleo), quando a P7 é desligada, no próximo início do motor e pela saída de emergência (`--thaw`). App que puxa de
volta > 50 MB/min ganha teto 1,5x maior; se chegaria ao tamanho antigo, é solto e fica 2 h de fora. Autoteste: teto real no
próprio motor (365 → 63 MB), solto pelo diário como após uma queda. Ainda não medida em uso real.

**Consultor de hardware** (`omega-ram.exe --hardware`, desde 04/12/2026, só lê, nada muda): CPU (registro + blocos de L3),
RAM pelo **SMBIOS** (slots, módulos, canal, velocidade base e a velocidade do código do módulo — o perfil XMP/EXPO não aparece
para o Windows, então `KF3600C18` = 3600 é lido do código), GPU pelo **NVML** (PCIe que a placa e a placa-mãe suportam × agora,
ReBAR pelo BAR1, driver), discos por `IOCTL_STORAGE_QUERY_PROPERTY` (NVMe/SATA/USB, HD por penalidade de busca), plano de energia,
HAGS, VBS/HVCI e onde estão os jogos. Gera recomendações com a evidência e grava `hardware.txt`. Neste PC: **canal único** (1×16 GB
em 4 slots) e **XMP desligado** (3600 rodando a 3200); o aviso "PCIe caiu para Gen2" das sessões é economia de energia (slot Gen4
confirmado pelo NVML); jogos no SSD SATA com 201 GB livres no NVMe (mover só se o perito mostrar travadas de leitura nesse disco).

**Perito separa a leitura de disco por disco físico** (desde 04/12/2026): cada travada "leitura de disco" diz qual disco leu mais
naquele instante e o que mora nele — o do pagefile (memória paginada) ou o do jogo (o jogo lendo os próprios arquivos) — e vira o
tipo `disco:<letras>` no relatório e no `ab-report`.

**Benchmark em toda sessão de jogo** (desde 04/12/2026): o perito guarda os tempos de quadro e grava no relatório da sessão o
**FPS médio, 1% low e 0,1% low** (FPS no percentil 99 e 99,9 do tempo de quadro) e **quais políticas estavam ligadas**.
`ram\ab-report.ps1 [-Game nome]` agrupa as sessões por jogo e por conjunto de políticas (travadas/h, FPS e lows ponderados pelos
minutos, causa mais comum): ligar/desligar uma política entre partidas é o experimento. As sessões do medidor antigo (até 22/12/2026)
ficam fora do relatório: os números delas estão inflados. Validado contra o C# em 8 gravações reais do PresentMon: mesmos quadros, mediana e
travadas (o porte esquecia o BOM das gravações e lia 0 quadros; achado e corrigido nessa comparação, com teste).

**Cérebro único** (`ram/engine/Brain.cs`, `%USERPROFILE%\.omega\brain.json`): memória por jogo e ciclo fechado entre diagnóstico
e ação. Um programa seu que causou ≥ 3 travadas numa sessão é **contido** nas próximas sessões daquele jogo (prioridade de CPU
abaixo do normal + EcoQoS) e liberado quando o jogo fecha; depois de 2 sessões contidas o cérebro confere: se as travadas/h dele
não caíram ≥ 30%, desfaz e não insiste mais. Jogo com ≥ 40% das travadas por leitura de disco vira "sensível a paginação" e a P1
pré-comprime ao abrir. Nunca contém sistema, anti-cheat, Defender ou voz/música (Discord, Spotify: só relata). Toda contenção
fica em `contained.txt` e é desfeita no próximo início se o engine morrer. O `events.jsonl` registra "preparado pelo cérebro" no início e
"o cérebro aprendeu" no fim.

**Recuperação**: cada processo rebaixado pela P2 é anotado em `lowered.txt` (PID + horário de início, então um PID reaproveitado nunca é tocado) e desfeito no início seguinte do engine. A tarefa tem um gatilho que se repete a cada 2 min (não faz nada enquanto ele roda): testado matando o engine à força, ele voltou sozinho em 45 s e devolveu a prioridade normal ao processo que tinha ficado baixo (o "reiniciar se falhar" do Agendador sozinho não trazia de volta). `omega-ram.exe --restore` desfaz manualmente; `ram\uninstall-ram-engine.ps1` para o engine, restaura tudo e remove a tarefa (`-Purge` apaga também os dados aprendidos). Custo medido do próprio engine: **~0,3% de CPU** fora de jogo (04/12/2026; quase tudo no retrato de processos a cada 10 s), 33 MB de memória privada, prioridade abaixo do normal. **Painel ao vivo: http://127.0.0.1:47820/** (só loopback, somente leitura). Dados em `%USERPROFILE%\.omega\ram`. Instalar: `ram\install-ram-engine.ps1` (sem UAC).

### Dev Drive (X:)
`perf\create-devdrive.ps1` (1 UAC): VHDX dinâmico de 60 GB em `D:\DevDrive`, ReFS no modo **Dev Drive**, confiável (Defender continua ativo, em **modo desempenho**: verificação assíncrona), montado no boot por uma tarefa SYSTEM; o arquivo da imagem só pode ser alterado por administradores. Medido com `perf\dev-bench.ps1` (6.000 arquivos pequenos em 300 pastas: criar/ler/listar/apagar): **NTFS 5,5–8,5 s → Dev Drive 1,8–2,9 s** (criar 4,4×, apagar 3×, listar 2× mais rápido). Mover projetos para X: é opcional. Remover: `perf\revert-devdrive.ps1` (recusa se houver arquivos).

### Medição (`perf/`, `gpu/`)
`perf\measure.ps1` (linha de base do Windows: criação de processo, arquivos, latência de acordar thread, CPU, RAM, repouso), `perf\boot-footprint.ps1`, `perf\find-periodic.ps1`, `perf\stall-probe.ps1`; `gpu\capture.ps1` + `gpu\analyze.ps1` (PresentMon 2.6 + NVML no jogo: FPS, 1%/0,1% low, travadas, limitado por CPU×GPU, latência, VRAM, motivos de corte, threads por módulo). Resultados em `perf\results` e `gpu\results`.

### Tokens de design
`#000` cápsulas · `rgba(255,255,255,.06)` placas · traço `rgba(255,255,255,.09)` · texto `#F5F5F7` / `rgba(235,235,245,.58)` ·
menta `#3DF2A0` · âmbar `#FFB547` · vermelho `#FF5A4F` · Segoe UI Variable · mola `cubic-bezier(.32,1.32,.48,1)` 520 ms.

## Instalação
**Instalador (`setup/`, 08/12/2026).** `setup\bin\omega-setup.exe` é um arquivo só (~9 MB) com tudo dentro:
- dock;
- motor de RAM com os painéis;
- hooks do Claude;
- camada de GPU;
- Modo Console;
- o visual do Windows: `apply-system`, o tema do menu e as fontes dos mods do Windhawk, compilados na instalação.

O que não vem dentro é baixado das fontes oficiais: Windhawk e Nilesoft Shell, pelo `winget`. O Rusty Files deixou de ser
instalado em 17/12/2026.

Abre numa janela do Edge com a nossa identidade e o Omeguinha no centro conduzindo. Ele cai e se apresenta, e reage aos
componentes que você marca.

Telas (17/12/2026):
- **Escolha**: "O Omega completo" (como antes) ou **"Só o deck"**: só o dock no lugar da barra de tarefas, mais o Claude no
  dock se houver Claude Code. Sem motor de RAM, Modo Console, camada de GPU nem visual do Windows; Omega Turbo, modo
  desempenho nos jogos e a pílula do Modo Omega desligados. Nesse modo os Ajustes do dock mostram só Dock e Baterias (o dock
  grava direto em `~/.omega/settings.json`, já que não há motor) e uma nota explicando como ter o resto (rodar o instalador
  de novo e escolher o Omega completo). Limitação: quem atualiza sozinho é o motor de RAM, então uma instalação "só o deck"
  não se atualiza; rodar um instalador mais novo atualiza.
- **"Do seu jeito"** (substitui o antigo questionário): prévia ao vivo do dock que acompanha cada mudança (ampliação que se
  sente passando o mouse na prévia, itens surgindo e sumindo, prévias das janelas depois do tempo escolhido, contadores
  vermelhos de não lidas, pontos de pendências, o dock deslizando para fora sobre uma janela maximizada). Controles: Lupa
  (0–60%), No dock (Música, Claude, Baterias, Brilho, Pen drives, Captura, Área de trabalho), Prévias das janelas (Não /
  Rápidas / Com calma), Sai da frente (esconder sobre janelas maximizadas), Tecla Windows (abre o menu do Omega no deck),
  Pendências, Mensagens não lidas, Bateria baixa; e, só no Omega completo, "O Omega": Windows leve nos jogos, Omega Turbo
  (experimental, começa desligado) e Modo Omega.
- **Componentes** (só no Omega completo).
- **Instalação**: uma barra contínua com porcentagem, uma linha por etapa com a própria linha de progresso e o estado
  "agora / pronto / não deu", com a etapa atual sempre à vista. No fim, o que foi instalado aparece em cartões.

Em cada etapa o Omeguinha faz uma cena:
- monta o dock;
- pisa no pente de RAM;
- chama o Claude;
- pede licença com um escudo antes do UAC;
- põe o headset para a GPU;
- congela uma janela para o Modo Console;
- pinta uma janela com o azul do Omega.

No fim, ele comemora. As partes de administrador (visual, GPU e Modo Console) rodam juntas numa cópia elevada: **um UAC só**.
Tudo fica em `%USERPROFILE%\.omega\app`, junto com os backups que o visual tira antes de mudar algo. O Omega aparece em
**Configurações → Aplicativos instalados**, com o desinstalador (instalação manual: `omega-setup.exe --register <repo>`, que o
`dock\install.ps1` chama; `--uninstall --quiet` remove sem janela). Os hooks são mesclados em `~/.claude/settings.json`
(backup em `settings.json.omega-bak`).

**Desinstalar:** por Aplicativos instalados, ou em **painel → Sobre e restaurar → Desinstalar…**. As duas abrem
`omega-setup.exe --uninstall`, a mesma janela, com o Omeguinha se despedindo. Há duas opções:
- "remover também as ferramentas": Windhawk e Nilesoft Shell (e o Rusty Files, se uma versão antiga do Omega o instalou);
- "apagar minhas preferências": `~/.omega`.

O desinstalador tira os hooks do Claude (só os do Omega) e roda `scripts\uninstall.ps1` elevado uma vez. Esse script desfaz
dock, RAM, GPU, Modo Console, mods e visual. Depois o desinstalador apaga a pasta `app` e a entrada do Windows.
```powershell
.\setup\build.ps1                                            # testa e gera setup\bin\omega-setup.exe
.\setup\bin\omega-setup.exe --demo                           # a experiência inteira, sem instalar nada
.\setup\bin\omega-setup.exe --demo --uninstall               # o desinstalador, sem remover nada
.\setup\bin\omega-setup.exe --demo --port 47830              # sem janela: abra http://127.0.0.1:47830/
```
Ou peça por peça:
```powershell
.\scripts\apply-system.ps1           # modo escuro, transparência, destaque menta, tema dos menus (reinicia o Explorer)
.\scripts\install-windhawk-mods.ps1  # dock, Explorer, Iniciar, Notificações (1 UAC)
.\dock\install.ps1                   # dock nativo em Rust (substitui o Zebar; -Uninstall volta)
.\ram\install-ram-engine.ps1         # motor de RAM (Rust; -CSharp instala o antigo)
.\ram\install-console.ps1            # Modo Console: parte administrativa (1 UAC)
.\gpu\install-gpu-layer.ps1          # camada de GPU (1 UAC)
```
`scripts\install-dock.ps1` instala o dock antigo do Zebar (só para voltar a ele).
Para ajustar o visual, edite `windhawk/omega-mods.json` e rode `install-windhawk-mods.ps1` de novo (aplica ao vivo, sem reiniciar).

## Reverter
```powershell
.\scripts\uninstall.ps1                # remove tudo: dock nativo, motor de RAM, GPU, Modo Console, mods, widgets e tema; restaura registro (1 UAC)
.\scripts\uninstall.ps1 -RemoveTools   # também desinstala Zebar, Nilesoft Shell e Windhawk
```
Rollback total: ponto de restauração **"Omega-Win: antes do redesign"**. Backups em `backup/`.

## Desenvolvimento dos widgets
`py -m http.server 5178 --directory zebar/omega` e abrir `tray.html` (dados simulados). Depois `.\scripts\install-dock.ps1`.

### Limitações conhecidas
- **Bloco de Notas**: a fonte só é aceita com o conjunto completo de campos (FontFamily, FontStyle, FontSize e os Localized*); os emojis não podem ser trocados por mod: o RichEdit dele escolhe a Segoe UI Emoji antes do fallback do DirectWrite. Os emojis seguem os Fluent do Windows.
- **Início com o Windows**: tarefa agendada `Omega-Win Zebar`, 20 s após o login e de novo a cada 2 min como vigia (reabre o Zebar se ele fechar) (a entrada `Run` falhou num login em que o WebView2 se atualizava). A biblioteca do Zebar fica em `zebar/omega/vendor/zebar/zebar.mjs` (sem internet no boot).
- **Nunca usar `Visibility=Collapsed` na bandeja nativa nem no fundo dos botões da barra**: aplicado ao vivo funciona, mas num início a frio do Explorer derruba a barra em loop (CoreMessaging, 0xc000027b; visto em 2026-11-24). A bandeja é escondida com `Opacity=0` + `IsHitTestVisible=False` + translação para fora da faixa, e o fundo dos botões com `Background@<estado>=Transparent` em cada estado visual. Toda mudança no styler da barra deve ser testada com um reinício do Explorer.
- **Desfoque atrás dos widgets do Zebar** (dock): testado e descartado. O acrílico do Windows 11 só desfoca janelas ativas (os widgets nunca ficam ativos) e o desfoque antigo (`SetWindowCompositionAttribute`) não aparece através do WebView2. Eles usam preto ~92%.
- **Zebar 3.3.1**: `ShellProcess.write` manda `processId` mas o backend espera `pid`; a pílula envia os dois (`send()` em `tray.js`).
- O provedor de bandeja do Zebar cria uma janela oculta de classe `Shell_TrayWnd`; o agente procura a barra real pelo processo do shell (`RealTray()`).
- Leitura do receptor 2.4G: depois de um timeout, a leitura HID pendente é abandonada; se o mouse acordar no meio, a próxima leitura pode se perder (sem impacto visto até aqui).
