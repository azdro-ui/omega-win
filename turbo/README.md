# Omega Turbo

Quadros a mais em qualquer jogo e em qualquer placa de vídeo, sem injetar nada no jogo e sem atrasar os comandos.

## As duas regras e como cada uma é cumprida

### 1. Sem atraso nos comandos
A geração de quadros comum **interpola**: espera o próximo quadro real para criar o do meio, e por isso atrasa tudo em
meio quadro ou mais. O Turbo nunca espera um quadro futuro. Ele faz duas coisas:

- **Reprojeção pelo mouse.** O Turbo lê o mouse do mesmo jeito que o jogo lê (Raw Input, só leitura). Um instante antes de
  cada atualização da tela, ele gira o último quadro real até onde a câmera já estaria com o movimento mais recente.
  Uma rotação pura da câmera move a imagem por uma transformação exata (homografia), que não depende da profundidade
  da cena. Assim, a mira responde **mais rápido do que no próprio jogo**: é a ideia do Reflex 2 Frame Warp da NVIDIA
  e do timewarp da realidade virtual, só que para qualquer jogo e qualquer placa.
- **Extrapolação do resto.** O movimento que não vem do mouse (andar, objetos) é previsto pelo fluxo óptico dos dois
  últimos quadros reais, para frente e nunca para trás.

Cada quadro real novo vai para a tela assim que chega e passa na frente de qualquer quadro gerado que esteja na fila.
O caminho da captura custa um tempo, e o **M0 mede quanto**. Esse tempo pode ser compensado de três formas:

1. **Limite de base.** Em jogos presos na placa de vídeo, o Turbo segura o jogo um pouco abaixo do máximo pelo limitador
   do driver. Isso esvazia a fila de renderização e economiza 1 a 2 quadros de atraso, mais do que a captura custa.
2. **Apresentação no último instante.** Cada quadro sai alinhado à atualização da tela, com fila de no máximo 1.
3. **Intercalação, se a medição mostrar que é preciso.** Os quadros reais aparecem direto do jogo, e o Turbo só desenha
   nos intervalos entre eles.

### 2. Não exige janela nem tela cheia sem bordas
No Windows 10 e 11, um jogo DirectX 9 a 12 em "tela cheia" já roda por baixo como uma janela sem bordas com modelo flip
(Otimizações de Tela Cheia), e o DirectX 12 nem tem tela cheia exclusiva de verdade. Por isso a captura (Windows.Graphics.Capture)
e uma camada por cima continuam funcionando com o jogo em tela cheia. Durante o Turbo, e sempre com reversão, o Omega:

- tira a marca "desativar otimizações de tela cheia" do executável, se existir;
- liga as "otimizações para jogos em janela" do Windows 11 para o executável, levando DirectX 10 e 11 antigos para o modelo flip;
- em jogos OpenGL e Vulkan com placa NVIDIA, usa o ajuste do driver "apresentar pela cadeia DXGI".

A camada do Turbo não recebe foco nem cliques (o jogo continua em primeiro plano) e fica fora das capturas de tela, para
o Turbo não capturar a si mesmo.

## Etapas
- **M0** (feito): capturar um jogo, mostrá-lo numa camada por cima e medir o atraso de cada etapa. Inclui um
  alvo de teste (`--testgame`) que roda em janela ou em tela cheia exclusiva.
- **M1** (feito): reprojeção pelo mouse com calibração automática (o Turbo cruza os movimentos do mouse com o deslocamento medido
  na imagem e descobre sozinho a sensibilidade e o campo de visão; se o mouse move um cursor em vez da câmera, a reprojeção desliga).
- **M2** (feito, sem o fluxo óptico): extrapolação por fluxo óptico, máscara automática da interface do jogo (o que fica parado enquanto a câmera gira
  não é deformado) e preenchimento das bordas reveladas.
- **M3**: limite de base pelo driver, ampliação de resolução (FSR 1, MIT) para PCs fracos, um botão Turbo por jogo no
  painel, e o perito medindo FPS real e FPS mostrado separadamente.

## Medido no M0 (08/12/2026, RTX 4060 Ti, tela de 240 Hz, alvo de teste a 40 q/s)
| | Em janela | Tela cheia exclusiva |
|---|---|---|
| Quadros capturados | 400 de 400 | 321 de 321 |
| Do jogo apresentar até o Turbo ter o quadro (selo nos pixels) | 3,0 ms (p95 5,7) | 3,7 ms (p95 6,4) |
| Trabalho do Turbo por quadro (cópia e apresentação) | 0,07 ms | 0,07 ms |
| Atraso somado até a tela | 1 atualização (4,17 ms) | 1 atualização (4,17 ms) |
| O jogo saiu da tela cheia ou ficou "tapado" | — | nunca (0 de 480 quadros) |

Duas armadilhas foram achadas nas medições e corrigidas:

- **Captura limitada a 60 Hz.** Por padrão, o Windows 11 só entrega a captura a cada ~16,7 ms, o que dava 13 ms de atraso e
  quadros irregulares. Agora o Turbo pede intervalo mínimo de 1 ms.
- **Mover a camada travava a captura.** Mover a camada pela thread de captura esperava a thread da janela e custava ~9 ms
  por quadro. Agora só move quando o jogo muda de lugar, e sem esperar.

O atraso somado de 1 atualização vale quando o jogo já era composto pelo DWM. Um jogo em tela cheia que estava em flip
independente sem o Turbo perde mais 1 atualização: até 8,3 ms a 240 Hz, ou 33 ms a 60 Hz. É esse custo que o M1
(reprojeção pelo mouse) e a intercalação precisam superar. Falta medir num jogo de verdade, inclusive DirectX 9,
OpenGL e jogos com anti-cheat.

## Medido no M1 (08/12/2026, mesma máquina, alvo de teste a 30 q/s com a câmera guiada pelo mouse simulado)
O mouse simulado é o mesmo movimento, calculado pelo relógio, no alvo e no Turbo. Assim dá para saber, a cada atualização
da tela, quanto a câmera mostrada está atrás do mouse naquele instante ("idade da câmera").

| | Idade da câmera (mediana) | p95 | Quadros na tela |
|---|---|---|---|
| Jogo sozinho, composto pelo Windows | 24,8 ms | 41,4 ms | 30/s |
| Jogo sozinho, flip independente (melhor caso nativo) | 20,6 ms | 37,3 ms | 30/s |
| Turbo sem reprojeção (`--no-warp`) | 24,8 ms | 45,2 ms | 240/s |
| **Turbo com reprojeção** | **5,1 ms** | **13,9 ms** | **240/s** |
| Turbo com previsão do mouse (`--predict 1`, experimental) | 0,1 ms | 24,0 ms | 240/s |

- **Calibração automática:** o Turbo descobriu sozinho, só pelas imagens, −0,2498 px por contagem (o valor verdadeiro era
  −0,2500) e o atraso do jogo, com confiança 1,000. O teste de unidade confirma que num jogo de cursor a confiança fica
  baixa e a reprojeção não liga.
- **Pontualidade:** 1 quadro entregue tarde em 2.638.
- **Previsão do mouse:** zera a mediana, mas erra nas mudanças bruscas de direção (p95 de 24 ms neste movimento
  simulado, que é mais agressivo que uma mão). Fica desligada até ser medida com um mouse de verdade.
- **Ainda não feito:**
  - As bordas reveladas pela virada repetem o pixel da beirada.
  - A interface do jogo (mira, placar) se move junto com a imagem.
  - O deslocamento é plano, sem a rotação exata.
  - Tudo isso é o M2, e nada foi testado num jogo de verdade nem com um mouse físico.

## Medido no M2 (08/12/2026, alvo de teste com câmera 3D de 90°, mira e barra de vida, 30 q/s, mouse simulado)
O M2 troca o deslocamento plano pela rotação de câmera de verdade e aprende sozinho:

- o campo de visão do jogo: as bordas andam mais que o centro numa virada, numa proporção que depende só dele;
- a interface do jogo: os pixels que ficam parados enquanto a câmera gira (mira, vida, placar) não são movidos;
- as bordas: a faixa revelada pela virada é preenchida com um borrão da beirada.

Médias de 2 rodadas:

| | Resultado |
|---|---|
| Campo de visão descoberto | 89,4° e 93,4° (verdadeiro 90°) |
| Sensibilidade descoberta | −0,2551 e −0,2440 px/contagem (verdadeira −0,2496), confiança 0,98–1,00 |
| Idade da câmera, jogo sozinho (composto / flip independente) | 24–28 ms / 20–24 ms (p95 ~40 / ~36 ms) |
| **Idade da câmera com o Turbo** | **4,6–4,7 ms (p95 17–20 ms)** |
| Erro perto das bordas, deslocamento plano (M1) | 38 px (p95 137–140 px) |
| **Erro perto das bordas, rotação (M2)** | **13–16 px (p95 53–58 px)** |
| Mira parada durante as viradas, com a máscara | 156/171 e 171/184 verificações (91–93%) |
| Mira parada durante as viradas, sem a máscara (`--no-hud`) | 0 de 187 |
| Quadros entregues tarde | 1 em 6.226 |

O que as medições ensinaram:

- **A própria mira do jogo puxava a calibração para zero.** O movimento agora é medido numa faixa a 35% da altura, longe da mira.
- **Em viradas rápidas a imagem anda mais de 100 px por quadro real.** O movimento passou a ser medido por busca de molde
  na faixa inteira.
- **O campo de visão só sai certo dos movimentos pequenos.** Nos grandes, as laterais saem da faixa.

O movimento simulado chega a 8 rad/s (475°/s), bem acima de uma mão, e é dele que vêm os p95 altos.

**Ainda não testado:**
- o giro vertical (pitch), que está escrito mas o alvo de teste só gira na horizontal;
- um jogo de verdade com mouse físico;
- a qualidade visual das bordas preenchidas.

A camada fica fora das capturas de tela, então só dá para ver ao vivo.

## Uso
```
omega-turbo --list                         janelas visíveis, para escolher o alvo
omega-turbo --testgame [--sim] [--fps 40] [--fullscreen] [--secs 15] [--walk] [--objects] [--load 0..]
omega-turbo --pass <parte do título> [--sim] [--walk] [--objects] [--no-warp] [--no-flow] [--no-pano] [--no-priority]
            [--predict 0..1] [--margin ms] [--secs 20]
```
- `--walk`, `--objects` (alvo de teste): a câmera anda para frente e para trás entre pilares, e um objeto laranja se move
  sozinho. Passados também ao `--pass`, o relatório mede o objeto contra a posição verdadeira.
- `--load N`: o alvo de teste prende a GPU (N/100 iterações por pixel, em 100 desenhos por quadro).
- `--no-flow`, `--no-pano`, `--no-priority`: desligam o fluxo residual, o panorama e a prioridade de GPU (para comparar).
- Cada sessão fica gravada em `~/.omega/turbo/sessions/` (as 20 últimas): um resumo `.json` e um `-reals.csv` com cada
  quadro real (movimento medido, concordância e, no alvo de teste, o movimento verdadeiro).

## Correções depois do primeiro teste no Valorant (08/12/2026)
No Valorant (125–225 q/s numa tela de 240 Hz), o Turbo nunca aprendeu o mouse: a confiança chegou no máximo a 0,89. A camada
ficou o tempo todo por cima só repetindo os quadros, o que somava uma atualização de atraso. Corrigido:

- **A camada só aparece quando ajuda:** com a reprojeção aprendida e o jogo abaixo de 85% da taxa da tela. Fora disso fica
  escondida e o jogo aparece direto, sem nada somado. Ela troca de estado no máximo uma vez por segundo.
- **Aprendizado robusto:** usa os últimos 20 s de movimento (até 600 pares), não 1 s. Descarta os pares que se afastam mais
  de 3× do erro típico (andar, outros jogadores, efeitos), refina o atraso só com os pares que ficaram e repete.
  O teste com um terço dos pares "sujos" acerta atraso e sensibilidade. O campo de visão sai da mediana, não da média.
- **Alvo de teste a 30 q/s:** ativo em 85% do tempo (os 15% restantes foram aprendendo). Idade da câmera 5,0 ms (p95 8,8 ms),
  contra 23,6 ms do jogo sozinho. Erro nas bordas com p95 de 37 px.
- **Alvo de teste a 230 q/s:** camada escondida 98% do tempo, "o jogo já está rápido".

## M3, primeira parte (08/12/2026): memória por jogo, início automático e ampliação
- **Início automático.** O dock (`agent_win.rs`, `turbo_for_front`) inicia `omega-turbo.exe --hwnd <janela> --auto` quando um
  jogo de verdade vem para a frente, uma vez por janela de jogo. O Turbo roda até o jogo fechar e grava as linhas em
  `~/.omega/turbo/last.txt`. Ele mesmo decide se roda, pelo painel:
  - "Omega Turbo" desligado: não roda;
  - "Jogos sem o Turbo": não roda nesses jogos;
  - jogos com anti-cheat (`game::ANTICHEAT`): só se estiverem em "Liberar em jogos com anti-cheat".

  Desligar no painel para o Turbo em até 2 s. Vai junto com o dock: instalador, CI e desinstalador.
- **Memória por jogo.** O que foi aprendido (atraso, sensibilidade, campo de visão, proporcionais à largura) fica em
  `~/.omega/turbo/games.json` e é usado já no primeiro segundo da sessão seguinte. Testado: sem memória, ~2 s aprendendo;
  com memória, ativo no primeiro segundo.
- **Checagem ao vivo** (`calib::check`): a cada 5 quadros reais, o Turbo confere se a imagem do último 1,5 s seguiu o mouse
  do jeito aprendido. Se não seguiu, ele some na hora. Isso cobre menu de compras, mapa, cursor e uma sensibilidade
  lembrada que mudou.
- **Mais travas.** A camada também some com outra janela na frente (Alt+Tab) e com o cursor do mouse aparecendo sobre o
  jogo. Escondido, o Turbo não desenha nada; só confere o estado a cada 15 ms.
- **Ampliação** (painel → "Ampliação para PCs fracos", ou `--upscale`): com o jogo numa janela menor que a tela, a camada
  cobre o monitor inteiro e amplia com Catmull-Rom e uma nitidez que recua nas bordas fortes, no espírito do FSR 1.
  O giro e a máscara da interface trabalham nos pixels do jogo. Testado: 960×540 mostrado em 1920×1080 (2×), 240 q/s,
  mira 5,3 ms atrás do mouse. O quadro salvo pelo próprio Turbo (`OMEGA_TURBO_DUMP`) mostra bordas nítidas e a mira parada.
- **Limites:**
  - Em tela cheia exclusiva numa resolução menor, quem amplia é o Windows ou o monitor, antes da captura: a ampliação do
    Turbo só funciona com o jogo em janela.
  - Restam pequenos rastros onde a imagem girada passa pela interface (uma cópia fraca da barra de vida, 2 px da mira).
  - O início pelo dock não foi exercitado de ponta a ponta. Testado: o modo `--hwnd --auto`, que é o que o dock chama.

## Turbo 2 (11/12/2026)
Implementa a proposta da [REVISAO.md](REVISAO.md). O que mudou:

- **Prioridade de GPU.** `SetGPUThreadPriority(7)` e a classe de agendamento "tempo real" do processo (sem administrador),
  mais o desenhista na prioridade máxima de thread. Antes, com o jogo prendendo a GPU, o `Present` do Turbo esperava a fila
  do jogo: mediana de 22 ms e p95 de 54 ms. Agora: 1,2 ms e 1,4 ms.
- **Medição por imagem inteira** (`motion.rs`), no lugar das duas faixas de 32 px:
  - uma cópia pequena de cada quadro real (160 px de largura), feita na GPU;
  - uma grade de blocos procurados do grosso ao fino em 3 níveis, perto do palpite do mouse aprendido e perto do zero;
  - um ajuste robusto (RANSAC + Gauss-Newton) da rotação exata da câmera (guinada, arfagem, rolagem).

  Custa 1,3 ms de CPU por quadro real. Cada eixo de cada bloco só conta se foi medido de verdade: uma listra vertical não
  diz nada sobre o movimento vertical.
- **Campo de visão pelo mesmo ajuste:** a distância focal que melhor explica todos os blocos nas viradas maiores (mediana
  das últimas 61). Antes: 86,6° a 88,4° para 90° verdadeiros. Agora: 89,7° a 90,0°.
- **Pares de 25 ms no ajuste do mouse:** a 144 q/s, o tremor na chegada dos quadros achatava a sensibilidade aprendida em
  16%. Agora fica a 1,6%.
- **Interface por bloco:** blocos que ficam parados enquanto o mundo gira (um painel aberto sobre parte da tela) entram na
  hora na máscara de interface, sem esperar o aprendizado lento.
- **Panorama do que já foi visto:** 2048×512 em guinada e arfagem absolutas. O que a virada revela além da borda vem do que
  foi visto ali nos últimos 12 quadros reais, sem interface nem bordas da janela. Sem isso, entra a cópia borrada.
- **Fluxo residual:** o que se move sozinho depois de descontar o giro (objetos, a paralaxe de andar) e se manteve em duas
  medições continua andando até a tela, levado para onde o conteúdo está no quadro mais novo.
- **Gravador de sessão**, a métrica do objeto em movimento, e a bateria de estresse comparando com a versão anterior.

### Medido (mesma máquina, tela de 240 Hz, alvo de teste 960×540, mouse simulado, cada rodada aprendendo do zero)
Duas casas: mediana · p95. "Antes" é a versão publicada, rodada no mesmo roteiro.

| Cenário | Medida | Antes | Turbo 2 |
|---|---|---|---|
| 30 q/s girando | erro perto das bordas | 17,2 · 37,6 px | 17,2 · 36,8 px |
| | mira no lugar nas viradas | 94% | 96% |
| | sensibilidade aprendida (erro) | +1,1% | +0,1% |
| GPU presa pelo jogo | chamada `Present` | 22,3 · 54,5 ms | 1,2 · 1,4 ms |
| | quadros mostrados | 37/s | 240/s |
| | mira no lugar nas viradas | 50 de 52 | 331 de 344 |
| | erro perto das bordas | 19,2 · 63,1 px | 15,3 · 52,7 px |
| Andando, com objeto | erro perto das bordas | 18,0 · 49,3 px | 16,7 · 36,1 px |
| | objeto em movimento: jogo sozinho → com o Turbo | — | 33,7 · 162,8 → 15,6 · 62,4 px |
| 60 q/s girando | câmera atrás do mouse | 5,1 · 7,4 ms | 5,3 · 7,6 ms |
| 144 q/s girando | sensibilidade aprendida (erro) | −15,9% | −1,6% |
| | câmera atrás do mouse | 6,2 · 8,6 ms | 5,5 · 7,3 ms |
| | erro perto das bordas | 19,6 · 44,4 px | 16,3 · 37,1 px |
| | quadros mostrados | 203/s | 227/s |
| | tempo ativo | 83% | 90% |
| Todos | campo de visão (verdadeiro 90°) | 86,6° a 88,4° | 89,7° a 90,0° |

### Limites
- **Só testado no alvo de teste.** O estimador novo ainda não rodou num jogo de verdade.
- **Fluxo e panorama:** o efeito no objeto é real, mas a medida é ruidosa: o próprio jogo sozinho varia de 19 a 60 px de
  mediana entre rodadas. Sem fluxo e sem panorama, na mesma bateria: 18,4 · 49,6 px.
- **Panorama:** só conferido visualmente no alvo de teste.
- **Rastros da interface:** continuam onde a máscara ainda não aprendeu a interface toda (uma cópia fraca da barra de vida
  nos primeiros segundos).
- **Sensibilidade com a GPU presa:** ficou 1,8% alta.
- **Não feitos:** a profundidade aprendida (andar com paralaxe completa), HDR e VRR (passos 8 e 9 da revisão).

## Turbo 2.1 (12/12/2026)
- **Previsão do mouse ligada** (`--predict 1` é o padrão; `--predict 0` desliga). Prevê só o trecho entre desenhar e a
  imagem aparecer (~5 ms). Duas travas evitam o tranco na parada de um arranco:
  - usa a velocidade dos últimos 3 ms quando ela é menor que a dos últimos 8 ms (a mão freando);
  - prevê zero quando o mouse fica 3 ms sem mandar nada.
- **Arrancos sem mouse aprendido:** 16 blocos procuram ±12 px a um quarto do tamanho antes dos demais, então um arranco
  de um quarto da tela entre dois quadros é achado.
- **Ajuste do mouse só com pares em que algo se moveu.** Com arrancos e pausas longas, os pares parados zeravam o "erro
  típico" do corte, e o corte jogava fora justamente os arrancos (sensibilidade aprendida 4× menor).
- **Checagem ao vivo só com pares em movimento**, pelo mesmo motivo: nos arrancos a camada sumia 26% do tempo; agora
  fica ativa 90–92%.
- **Uma medição só vale com 60% dos blocos concordando** (era 40%: arrancos rápidos passavam com casamentos errados).
- **Cenário novo de estresse com arrancos e paradas** (`OMEGA_SIM_FLICKS`). A bateria agora fica em `turbo/stress/`:
  - `stress.ps1` guarda e restaura `settings.json` sozinho;
  - `digest.py` compara as rodadas.

| Medida (mediana · p95) | Turbo 2 | Turbo 2.1 |
|---|---|---|
| 30 q/s: câmera atrás do mouse | 5,5 · 8,0 ms | 0,2 · 1,2 ms |
| 30 q/s: erro no centro | 10,7 · 22,1 px | 0,6 · 3,2 px |
| 60 q/s: erro perto das bordas | 17,6 · 37,2 px | 2,4 · 12,9 px |
| 144 q/s: erro perto das bordas | 13,1 · 33,8 px | 2,4 · 11,1 px |
| GPU presa: erro no centro | 9,3 · 31,5 px | 4,5 · 20,5 px |
| Arrancos a 60 q/s: erro no centro (sem → com previsão) | 10,5 · 36,1 px | 3,8 · 15,7 px |

**Limites:**
- **Mouse simulado.** A previsão num mouse real (sensores de 1000 Hz, mãos de verdade) ainda não foi testada.
- **`Present` mais lento.** A mediana da chamada `Present` subiu de ~0,15 ms para ~1,3 ms em alguns cenários. Os quadros
  continuaram saindo a tempo (240/s, nenhuma entrega atrasada a mais), mas a causa não foi investigada.
- **Camada direto na tela não tentada.** Independent flip ou MPO tiraria mais ~4 ms, mas precisa de PresentMon para medir
  e depende de driver.
- **Pares de 50 ms no ajuste não testados.** O ruído entre rodadas (±1,5% na sensibilidade) é maior que o ganho esperado.
